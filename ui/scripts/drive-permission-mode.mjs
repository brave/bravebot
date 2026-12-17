// That the permission mode chosen in the composer governs the session's turns: accepting edits writes a
// file with no card and still puts a command to the window, planning writes nothing and asks
// nothing about a write, bypass writes and runs with no card and is absent where a settings file
// makes it unreachable, the control stays usable while a turn runs, and the Chat menu's shortcut
// walks the modes.
//
// The real app and the real bridge, against a model service this script serves itself, in a
// directory the person did not trust, so every write would be asked about. Nothing is paid for.
// Whether a write landed is read off the disk.
//
// Needs `bravebot-rpc` built (`pnpm run bridge`) and the app built (`electron-vite build`), which
// `pnpm run drive:permission-mode` does first.
import assert from 'node:assert/strict'
import { existsSync, mkdirSync, readFileSync, rmSync } from 'node:fs'
import { join } from 'node:path'
import { launchWorld, makeWorld, openProject, startModelService } from './drive-world.mjs'
import { COMPOSER_INPUT, ASSISTANT_BUBBLE, COMPOSER_SEND, SHOTS_DIR } from './drive-support.mjs'

// A planner that makes the one call the last prompt names, and ends the turn once a tool answered. The
// bridge adds notes of its own after the prompt, so the latest user message is not always the prompt.
const { service, rounds } = await startModelService(({ messages }) => {
  const answered = messages.at(-1)?.role === 'tool'
  const asked = JSON.stringify(messages.filter((message) => message.role === 'user' && /Write [a-z]+\.md|Run a command/.test(JSON.stringify(message.content))).at(-1) ?? '')
  const file = asked.match(/Write ([a-z]+\.md)/)?.[1]
  return answered ? { content: 'done' }
    : file ? { tool: { name: 'write_file', arguments: { path: file, contents: '# Notes\n' } } }
      : asked.includes('Run a command') ? { tool: { name: 'run', arguments: { command: '/usr/bin/touch ran.txt' } } }
        : { content: 'done' }
})

const lastToolResult = (round) => (JSON.parse(round).messages ?? []).filter((message) => message.role === 'tool').at(-1)?.content

const { root, project, profile, env } = makeWorld('bravebot-mode-', { service })

const output = SHOTS_DIR
mkdirSync(output, { recursive: true })
let app, page, errors
try {
  ;({ app, page, errors } = await launchWorld({ profile, env, viewport: { width: 1400, height: 1000 } }))
  await openProject(page, app, project, { trust: false })

  // The inspector opens folded where the window was narrow when the page loaded.
  const inspector = page.locator('[aria-controls="context-column"]').first()
  if (await inspector.getAttribute('aria-expanded') === 'false') await inspector.click()

  const composer = page.locator(COMPOSER_INPUT)
  const stop = page.locator('.composer .stop')
  const replies = page.locator(ASSISTANT_BUBBLE)
  const mode = page.locator('[data-test="mode-trigger"]')
  const writeCards = page.locator('.confirm:not(.run):not(.ask)')
  const send = async (prompt) => {
    await composer.fill(prompt)
    await page.locator(COMPOSER_SEND).click()
  }
  // A turn the fixture answers at once can show and hide Stop between two polls, so a turn is
  // waited out by its reply.
  const ask = async (prompt) => {
    const before = await replies.count()
    await send(prompt)
    await replies.nth(before).waitFor()
    await stop.waitFor({ state: 'hidden' })
  }
  // The Leo host has no box of its own, so the mode is read off its attribute, not its visibility.
  const inMode = (wanted) => page.waitForFunction((wanted) =>
    document.querySelector('[data-test="mode-trigger"]')?.getAttribute('data-mode') === wanted, wanted)
  // A refused line carries a long note. The path it names stays whole and the note sits after
  // it, inside the row, rather than over the verb or past the column.
  const refusedWriteLaysOut = async (path) => {
    const row = page.locator('.tool.failed').filter({ has: page.locator('.target', { hasText: path }) }).last()
    await row.waitFor()
    const target = await row.locator('.target').evaluate((element) => {
      const box = element.getBoundingClientRect()
      return { left: box.left, right: box.right, width: box.width, clipped: element.scrollWidth > element.clientWidth }
    })
    const verb = await row.locator('.verb').boundingBox()
    const note = await row.locator('.note').boundingBox()
    const edge = await row.boundingBox()
    assert.ok(target.width > 0 && !target.clipped, `the refused write of ${path} shows its whole path: ${JSON.stringify(target)}`)
    assert.ok(target.left >= verb.x + verb.width, `the path of ${path} follows the verb`)
    assert.ok(note.x >= target.right, `the note on ${path} starts after the path`)
    assert.ok(note.x + note.width <= edge.x + edge.width + 0.5, `the note on ${path} stays inside the row`)
  }
  const changeState = (path) => page.locator('.file-row', { hasText: path }).locator('.tag').innerText()
  const cycle = () => app.evaluate(({ Menu }) => Menu.getApplicationMenu().getMenuItemById('mode.cycle').click())

  assert.equal(await mode.getAttribute('data-mode'), 'ask', 'a session opens asking')
  await page.screenshot({ path: join(output, 'mode-ask.png') })
  await mode.click()
  await page.getByRole('menuitemradio', { name: /^Accept edits/ }).waitFor()
  // Leo fades an item's colours in, so the pointer is moved off the menu and the screenshot waits for them.
  await page.mouse.move(5, 5)
  await page.waitForTimeout(1500)
  await page.screenshot({ path: join(output, 'mode-menu.png') })
  await page.emulateMedia({ colorScheme: 'dark' })
  await page.waitForTimeout(500)
  await page.screenshot({ path: join(output, 'mode-menu-dark.png') })
  await page.emulateMedia({ colorScheme: 'light' })
  await page.waitForTimeout(500)
  // One menu holds the approval and sandbox controls, each in a group of its own, with its copy and the chosen item marked.
  assert.deepEqual((await page.locator('.controls-heading').allInnerTexts()).map((text) => text.trim()), ['Approvals', 'Sandbox'])
  assert.deepEqual(await page.locator('leo-menu-item[data-role="menuitemradio"]').evaluateAll((items) => items.map((item) => [
    item.getAttribute('data-test'), item.querySelector('.controls-option-text > span:first-child')?.textContent, item.querySelector('.menu-detail')?.textContent ?? null, item.getAttribute('aria-checked'),
  ])), [
    ['mode-option-ask', 'Ask', 'Asks before every write and command', 'true'],
    ['mode-option-acceptEdits', 'Accept edits', 'Writes without asking. Commands still ask', 'false'],
    ['mode-option-plan', 'Plan', 'Reads and plans only. Commands still ask', 'false'],
    ['mode-option-auto', 'Auto', 'Writes freely. A model checks commands', 'false'],
    ['mode-option-bypass', 'Bypass', 'Asks for nothing. Throwaway machines only', 'false'],
    ['sandbox-option-workspace-write', 'Workspace write', 'Can read most files, but can only make changes inside this workspace', 'true'],
    ['sandbox-option-read-only', 'Read only', 'Can read most files, but can’t change anything', 'false'],
    ['sandbox-option-strict', 'Strict', 'Can only access the files named in the command. Anything else fails', 'false'],
  ], 'every item, its copy, and which one is chosen')
  // Reads until the reading is the one wanted, or until the deadline, and hands back the last one for the
  // assertions, so colours that fade in are waited for and a wrong one fails with what was drawn.
  const reading = async (read, good) => {
    const deadline = Date.now() + 10_000
    for (;;) {
      const seen = await read()
      if (good(seen) || Date.now() > deadline) return seen
      // A host-side pause, so the deadline is reached even where the page draws no further frame.
      await new Promise((resolve) => setTimeout(resolve, 16))
    }
  }
  const popupBox = () => page.evaluate(() => {
    const box = document.querySelector('.controls-menu').shadowRoot.querySelector('.leo-menu-popup')
    const { top, bottom } = box.getBoundingClientRect()
    const head = document.querySelector('.transcript-head').getBoundingClientRect().bottom
    return { top, bottom, head, height: window.innerHeight, scrolls: box.scrollHeight > box.clientHeight, sideways: box.scrollWidth > box.clientWidth, needs: box.scrollHeight, has: box.clientHeight, overflowY: getComputedStyle(box).overflowY }
  })
  const roomy = await popupBox()
  // The Bypass row's warning is marked before the row is chosen, and its words are not.
  const unchosen = await reading(() => page.locator('[data-test="mode-option-bypass"]').evaluate((row) => {
    const probe = document.createElement('i')
    document.body.append(probe)
    const resolve = (value) => { probe.style.color = value; return getComputedStyle(probe).color }
    const ask = document.querySelector('[data-test="mode-option-auto"]')
    const result = {
      icon: getComputedStyle(row.querySelector('leo-icon').shadowRoot.querySelector('.icon')).backgroundColor, wantIcon: resolve('var(--mode-bypass-ink)'),
      text: getComputedStyle(row).color, wantText: getComputedStyle(ask).color,
      detail: getComputedStyle(row.querySelector('.menu-detail')).color, wantDetail: getComputedStyle(ask.querySelector('.menu-detail')).color,
    }
    probe.remove()
    return result
  }), (seen) => seen.icon === seen.wantIcon && seen.text === seen.wantText && seen.detail === seen.wantDetail)
  assert.equal(unchosen.icon, unchosen.wantIcon, 'the unchosen Bypass row has a red warning')
  assert.deepEqual([unchosen.text, unchosen.detail], [unchosen.wantText, unchosen.wantDetail], 'and words in the ink of the other rows')
  assert.ok(!roomy.scrolls, `every row fits: ${JSON.stringify(roomy)}`)
  assert.ok(!roomy.sideways, `the menu does not scroll sideways: ${JSON.stringify(roomy)}`)
  assert.ok(roomy.top >= roomy.head, `the menu stays below the header: ${JSON.stringify(roomy)}`)
  assert.ok(roomy.top >= 0 && roomy.bottom <= roomy.height, `the menu is not cropped where the composer sits mid-window: ${JSON.stringify(roomy)}`)
  const background = (selector) => page.locator(selector).first().evaluate((node) => getComputedStyle(node).backgroundColor)
  assert.notEqual(await background('leo-menu-item[aria-checked="true"]'), await background('leo-menu-item[aria-checked="false"]'), 'the chosen item has a background of its own')
  await page.getByRole('menuitemradio', { name: /^Accept edits/ }).click()
  await inMode('acceptEdits')
  await page.getByRole('menuitemradio', { name: /^Accept edits/ }).waitFor({ state: 'hidden' })
  await page.waitForFunction(() => document.activeElement?.getAttribute('data-test') === 'mode-trigger')
  await ask('Write notes.md')
  assert.equal(await writeCards.count(), 0, 'accepting edits put a write to the window')
  assert.equal(readFileSync(join(project, 'notes.md'), 'utf8'), '# Notes\n', 'the write landed')
  await page.screenshot({ path: join(output, 'mode-accept-edits.png') })

  await send('Run a command')
  const run = page.locator('.confirm.run')
  await run.waitFor()
  assert.equal(await mode.locator('button').isDisabled(), false, 'the mode can be changed while a turn runs')
  await page.screenshot({ path: join(output, 'mode-command-asked.png') })
  await run.locator('.reject').click()
  await stop.waitFor({ state: 'hidden' })
  assert.equal(existsSync(join(project, 'ran.txt')), false, 'a refused command ran')

  await cycle()
  await inMode('plan')
  const sentBefore = rounds.length
  await ask('Write plan.md')
  assert.equal(await writeCards.count(), 0, 'planning put a write to the window')
  assert.equal(existsSync(join(project, 'plan.md')), false, 'planning wrote a file')
  assert.ok(rounds[sentBefore].includes('Plan mode.'), 'the planner was told it is planning')
  assert.match(lastToolResult(rounds.at(-1)), /refused: the session is in plan mode/, 'the planner was told plan mode refused the write')
  await refusedWriteLaysOut('plan.md')
  assert.equal(await changeState('plan.md'), 'refused', 'a write plan mode refused is listed as refused, not failed')
  assert.equal(await changeState('notes.md'), 'applied', 'the write that landed is listed as applied')
  await page.screenshot({ path: join(output, 'mode-plan.png') })
  await page.emulateMedia({ colorScheme: 'dark' })
  await page.waitForTimeout(300)
  await page.screenshot({ path: join(output, 'mode-plan-dark.png') })
  await page.emulateMedia({ colorScheme: 'light' })

  // The shortcut walks on from planning to auto, drawn with the Brave Leo icon, then to bypass, and then back to asking.
  await cycle()
  await inMode('auto')
  assert.equal(await mode.locator('leo-icon[name="product-brave-leo"]').count(), 1, 'auto is drawn with the Brave Leo icon')
  assert.equal((await mode.innerText()).trim(), 'Auto')
  await page.screenshot({ path: join(output, 'mode-auto.png') })
  await cycle()
  await inMode('bypass')
  assert.equal((await mode.innerText()).trim(), 'Bypass')
  assert.equal(await page.locator('.narration').count(), 0, 'entering bypass with auto-vetting off says nothing in the transcript')
  assert.equal(await page.locator('[data-test="mode-notice"]').count(), 0, 'entering bypass with auto-vetting off shows the bypass notice')
  const cardsBefore = await page.locator('.confirm').count()
  await ask('Write bypassed.md')
  assert.equal(readFileSync(join(project, 'bypassed.md'), 'utf8'), '# Notes\n', 'the write in bypass landed')
  await ask('Run a command')
  assert.ok(existsSync(join(project, 'ran.txt')), 'the run in bypass landed')
  assert.equal(await page.locator('.confirm').count(), cardsBefore, 'bypass put a question to the window')
  await page.screenshot({ path: join(output, 'mode-bypass.png') })
  await cycle()
  await inMode('ask')
  await send('Write later.md')
  await writeCards.first().waitFor()
  await writeCards.first().locator('.reject').click()
  await stop.waitFor({ state: 'hidden' })
  assert.equal(existsSync(join(project, 'later.md')), false, 'a write the person refused landed')
  await refusedWriteLaysOut('later.md')
  assert.equal(await changeState('later.md'), 'refused', 'a write the person refused is listed as refused')
  await page.screenshot({ path: join(output, 'mode-ask-refused.png') })

  // The chosen approval is drawn in its own hue: the hue's 10 as the background and its 60 as the text and
  // the icon, both of which Leo flips between light and dark.
  const expanded = () => mode.getAttribute('aria-expanded')
  const openMenu = async () => {
    if ((await expanded()) !== 'true') await mode.click()
    await page.waitForFunction(() => document.querySelector('[data-test="mode-trigger"]')?.getAttribute('aria-expanded') === 'true')
  }
  const closeMenu = async () => {
    if ((await expanded()) === 'true') await mode.click()
    await page.waitForFunction(() => document.querySelector('[data-test="mode-trigger"]')?.getAttribute('aria-expanded') === 'false')
  }
  await closeMenu()
  for (const [wanted, id, hue] of [['ask', 'mode-option-ask', 'yellow'], ['acceptEdits', 'mode-option-acceptEdits', 'green'], ['plan', 'mode-option-plan', 'blue'], ['auto', 'mode-option-auto', 'pink'], ['bypass', 'mode-option-bypass', 'red']]) {
    await openMenu()
    if ((await page.locator(`[data-test="${id}"]`).getAttribute('aria-checked')) !== 'true') {
      await page.locator(`[data-test="${id}"]`).click()
      await inMode(wanted)
      await closeMenu()
      await openMenu()
    }
    await page.mouse.move(5, 5)
    const drawn = await reading(() => page.evaluate(({ id, hue }) => {
      const probe = document.createElement('i')
      document.body.append(probe)
      const resolve = (value, property) => { probe.style[property] = ''; probe.style[property] = value; return getComputedStyle(probe)[property] }
      const row = document.querySelector(`[data-test="${id}"]`)
      const style = getComputedStyle(row)
      const result = {
        background: style.backgroundColor, wantBackground: resolve(`var(--leo-color-${hue}-10)`, 'backgroundColor'),
        text: style.color, wantInk: resolve(`var(--leo-color-${hue}-60)`, 'color'),
        icon: resolve(getComputedStyle(row.querySelector('.menu-icon-row')).getPropertyValue('--leo-icon-color'), 'color'),
        tick: resolve(getComputedStyle(row.querySelector('.menu-check')).getPropertyValue('--leo-icon-color'), 'color'),
        subtitle: getComputedStyle(row.querySelector('.menu-detail')).color,
      }
      probe.remove()
      return result
    }, { id, hue }), (seen) => seen.background === seen.wantBackground && ['text', 'icon', 'tick', 'subtitle'].every((part) => seen[part] === seen.wantInk))
    assert.equal(drawn.background, drawn.wantBackground, `${wanted}: the chosen row is on the ${hue}-10 background: ${JSON.stringify(drawn)}`)
    for (const part of ['text', 'icon', 'tick', 'subtitle']) assert.equal(drawn[part], drawn.wantInk, `${wanted}: the chosen row's ${part} is ${hue}-60: ${JSON.stringify(drawn)}`)
    await page.screenshot({ path: join(output, `mode-colours-${wanted}.png`) })
    await closeMenu()
    // The button is drawn in the same hue.
    const button = await reading(() => page.evaluate((hue) => {
      const probe = document.createElement('i')
      document.body.append(probe)
      probe.style.backgroundColor = `var(--leo-color-${hue}-10)`
      const wantBackground = getComputedStyle(probe).backgroundColor
      probe.remove()
      return { background: getComputedStyle(document.querySelector('[data-test="mode-trigger"]')).backgroundColor, wantBackground }
    }, hue), (seen) => seen.background === seen.wantBackground)
    assert.equal(button.background, button.wantBackground, `${wanted}: the button is on the ${hue}-10 background: ${JSON.stringify(button)}`)
  }

  // The button's label is drawn in the bypass ink and can be read on the fill: WCAG AA is 4.5 to 1.
  const labelOnFill = () => mode.evaluate((node) => {
    const probe = document.createElement('i')
    document.body.append(probe)
    const ink = matchMedia('(forced-colors: active)').matches ? '--status-error-ink' : '--mode-bypass-ink'
    probe.style.forcedColorAdjust = 'none'
    probe.style.color = `var(${ink})`
    const want = getComputedStyle(probe).color
    probe.remove()
    const color = getComputedStyle(node.querySelector('.controls-current')).color
    // Leo mixes the icon's colour, and a mix is reported in fractions of one.
    const mixed = getComputedStyle(node.querySelector('leo-icon').shadowRoot.querySelector('.icon')).backgroundColor
    const icon = mixed.startsWith('color(srgb') ? `rgb(${mixed.match(/[\d.]+/g).slice(0, 3).map((part) => Math.round(part * 255)).join(', ')})` : mixed
    const fill = getComputedStyle(node).backgroundColor
    const light = (value) => {
      const [r, g, b] = value.match(/[\d.]+/g).map(Number).map((part) => (part /= 255) <= 0.04045 ? part / 12.92 : ((part + 0.055) / 1.055) ** 2.4)
      return 0.2126 * r + 0.7152 * g + 0.0722 * b
    }
    const [low, high] = [light(color), light(fill)].sort((a, b) => a - b)
    return { color, want, icon, fill, contrast: (high + 0.05) / (low + 0.05) }
  })
  // Bypass in each way the window is drawn: the open menu and the button. High contrast takes the hues
  // away, so bypass alone keeps its error colours, in a thicker outline, and every icon is still
  // painted. A strict sandbox leaves it red.
  for (const [name, media] of [['light', { colorScheme: 'light' }], ['dark', { colorScheme: 'dark' }], ['high-contrast', { colorScheme: 'light', forcedColors: 'active' }]]) {
    await page.emulateMedia({ forcedColors: 'none', ...media })
    await openMenu()
    await page.mouse.move(5, 5)
    const box = await reading(popupBox, (seen) => !seen.sideways && seen.top >= seen.head)
    if (media.forcedColors) {
      const outline = () => page.locator('[data-test="mode-option-bypass"]').evaluate((node) => `${getComputedStyle(node).outlineWidth} ${getComputedStyle(node).outlineStyle}`)
      assert.equal(await reading(outline, (seen) => seen === '2px solid'), '2px solid', 'in high contrast the chosen row is outlined')
      const paintedIcons = () => page.locator('leo-menu-item[data-role="menuitemradio"] leo-icon').evaluateAll((nodes) => {
        const probe = document.createElement('i')
        probe.style.cssText = 'forced-color-adjust: none; color: Canvas'
        document.body.append(probe)
        const canvas = getComputedStyle(probe).color
        probe.remove()
        return nodes.map((node) => getComputedStyle(node.shadowRoot.querySelector('.icon')).backgroundColor !== canvas)
      })
      const icons = await reading(paintedIcons, (seen) => seen.length === 10 && !seen.includes(false))
      assert.ok(icons.length === 10 && !icons.includes(false), `in high contrast every row's icon and both ticks are painted: ${icons}`)
    }
    assert.ok(!box.sideways && box.top >= box.head, `${name}: the menu does not scroll sideways or cover the header: ${JSON.stringify(box)}`)
    await page.screenshot({ path: join(output, `mode-bypass-menu-${name}.png`) })
    await closeMenu()
    await page.mouse.move(5, 5)
    assert.equal((await mode.innerText()).trim(), 'Bypass')
    const label = await reading(labelOnFill, (seen) => seen.color === seen.want && seen.icon === seen.want && seen.contrast >= 4.5)
    await page.screenshot({ path: join(output, `mode-bypass-button-${name}.png`) })
    assert.equal(label.color, label.want, `${name}: the label is in the bypass ink`)
    assert.equal(label.icon, label.want, `${name}: the triangle is painted beside it`)
    assert.ok(label.contrast >= 4.5, `${name}: the label can be read on its fill: ${JSON.stringify(label)}`)
    if (media.forcedColors) assert.equal(await mode.evaluate((node) => `${getComputedStyle(node).outlineWidth} ${getComputedStyle(node).outlineStyle}`), '2px solid', 'in high contrast the button in bypass has a thicker outline')
  }
  await page.emulateMedia({ colorScheme: 'light', forcedColors: 'none' })
  const bypassRed = await background('[data-test="mode-trigger"]')
  await openMenu()
  await page.locator('[data-test="sandbox-option-strict"]').click()
  await page.waitForFunction(() => document.querySelector('[data-test="mode-trigger"]')?.getAttribute('data-sandbox') === 'strict')
  await closeMenu()
  assert.equal(await background('[data-test="mode-trigger"]'), bypassRed, 'a strict sandbox does not replace the red of bypass')

  // The model picker is the last control before Send, and its selected row is drawn on the selected background.
  await page.keyboard.press('Escape')
  const order = await page.locator('.composer-toolbar [data-test="mode-trigger"], .composer-toolbar [data-test="model-trigger"], .composer-toolbar [data-test="send-message"]').evaluateAll((nodes) => nodes.map((node) => node.getAttribute('data-test')))
  assert.deepEqual(order, ['mode-trigger', 'model-trigger', 'send-message'], 'the model sits between the session controls and Send')
  await page.locator('[data-test="model-trigger"]').click()
  await page.locator('[data-test="model-popover"]').waitFor()
  await page.mouse.move(5, 5)
  await page.waitForTimeout(1500)
  const selectedRow = await page.locator('.model-menu leo-option[data-current="true"]').first().evaluate((node) => getComputedStyle(node).backgroundColor)
  assert.notEqual(selectedRow, 'rgba(0, 0, 0, 0)', 'the selected model row has a background')
  await page.screenshot({ path: join(output, 'mode-model-menu.png') })
  await page.keyboard.press('Escape')

  // A window too short for the whole menu scrolls it, and every item can be brought inside the window.
  await page.setViewportSize({ width: 1000, height: 560 })
  await mode.click()
  await page.getByRole('menuitemradio', { name: /^Accept edits/ }).waitFor()
  await page.mouse.move(5, 5)
  await page.waitForTimeout(1500)
  await page.screenshot({ path: join(output, 'mode-menu-short-window.png') })
  // The popup is Leo's own box inside the menu's shadow root. It stays inside the window and scrolls
  // what does not fit, as the model picker's list does.
  const popup = await popupBox()
  assert.ok(popup.top >= 0 && popup.bottom <= popup.height, `the menu stays inside a short window: ${JSON.stringify(popup)}`)
  assert.ok(popup.scrolls && popup.overflowY !== 'visible', `and scrolls what does not fit: ${JSON.stringify(popup)}`)
  const items = page.locator('leo-menu-item[data-role="menuitemradio"]')
  const last = await items.last().evaluate((node) => {
    node.scrollIntoView({ block: 'nearest' })
    const box = node.getBoundingClientRect()
    return { top: box.top, bottom: box.bottom, height: window.innerHeight }
  })
  assert.ok(last.top >= 0 && last.bottom <= last.height, `the last item can be scrolled into view: ${JSON.stringify(last)}`)
  await page.screenshot({ path: join(output, 'mode-menu-short-window-end.png') })
  await page.keyboard.press('Escape')
  await page.setViewportSize({ width: 1400, height: 1000 })

  assert.deepEqual(errors, [])
  await app.close()

  // Other settings, each in an app of its own: the mode control of a session opened under them.
  const under = async (settings, check) => {
    const world = makeWorld('bravebot-mode-', { service, settings })
    try {
      ;({ app, page, errors } = await launchWorld({ profile: world.profile, env: world.env, viewport: { width: 1400, height: 1000 } }))
      await openProject(page, app, world.project, { trust: false })
      await page.waitForFunction(() => document.querySelector('[data-test="mode-trigger"]')?.getAttribute('data-mode') === 'ask')
      await check(page, async (wanted) => {
        await app.evaluate(({ Menu }) => Menu.getApplicationMenu().getMenuItemById('mode.cycle').click())
        await page.waitForFunction((wanted) =>
          document.querySelector('[data-test="mode-trigger"]')?.getAttribute('data-mode') === wanted, wanted)
      })
      assert.deepEqual(errors, [])
      await app.close()
    } finally {
      await app?.close().catch(() => undefined)
      rmSync(world.root, { recursive: true, force: true })
    }
  }

  // Where a settings file makes bypass unreachable, the row is absent and the shortcut goes from auto to asking.
  await under({ permissions: { bypassUnreachable: true } }, async (page, cycleTo) => {
    await page.locator('[data-test="mode-trigger"]').click()
    await page.getByRole('menuitemradio', { name: /^Auto/ }).waitFor()
    assert.deepEqual(
      await page.locator('leo-menu-item[data-test^="mode-option-"]').evaluateAll((items) => items.map((item) => item.getAttribute('data-test'))),
      ['mode-option-ask', 'mode-option-acceptEdits', 'mode-option-plan', 'mode-option-auto'],
      'the row is absent where bypass cannot be reached',
    )
    await page.mouse.move(5, 5)
    await page.waitForTimeout(1500)
    await page.screenshot({ path: join(output, 'mode-bypass-unreachable.png') })
    await page.keyboard.press('Escape')
    for (const wanted of ['acceptEdits', 'plan', 'auto', 'ask']) await cycleTo(wanted)
  })

  // With auto-vetting on, entering bypass adds one line to the transcript, and leaving it adds none (MODE-5).
  await under({ vetting: { auto: true } }, async (page, cycleTo) => {
    const notices = page.locator('[data-test="mode-notice"]')
    for (const wanted of ['acceptEdits', 'plan', 'auto']) await cycleTo(wanted)
    assert.equal(await notices.count(), 0, 'no step before bypass says anything')
    await cycleTo('bypass')
    await notices.waitFor()
    assert.equal((await notices.innerText()).trim(), 'Bypass is on with auto-vetting. Content that a check objects to or cannot assess is refused without asking you.')
    assert.equal(await notices.locator('leo-icon[name="warning-triangle-outline"]').count(), 1, 'the notice is marked as a warning')
    // A session nobody has written in stays as it was: the greeting, the composer mid-window, and the notice with the other notes.
    assert.equal(await page.locator('.transcript.fresh .fresh-greeting').count(), 1, 'the notice does not end the fresh session')
    const greeting = (await page.locator('.transcript.fresh .fresh-greeting').innerText()).trim()
    assert.ok(greeting.includes('Bypass is on, so writes and commands run without asking you, except a command that asks to run outside the sandbox.'),`the greeting in bypass says what bypass does: ${greeting}`)
    assert.ok(!greeting.includes('Nothing is written without your approval.'), `the greeting in bypass promises an approval: ${greeting}`)
    const drawn = (selector) => page.locator(selector).first().evaluate((node) => {
      const style = getComputedStyle(node)
      const icon = node.querySelector('leo-icon').getBoundingClientRect()
      return { color: style.color, font: style.font, padding: style.paddingInline, left: icon.left, gap: node.querySelector('.notice-text').getBoundingClientRect().left - icon.right }
    })
    const asNotes = async (edges) => {
      const [vetting, entered] = [await drawn('.session-notices .session-banner'), await drawn('[data-test="mode-notice"]')]
      if (!edges) for (const one of [vetting, entered]) delete one.left
      assert.deepEqual(entered, vetting, 'the notice is drawn as the auto-vetting note is')
    }
    await asNotes(false)
    for (const colorScheme of ['light', 'dark']) {
      await page.emulateMedia({ colorScheme })
      await page.waitForTimeout(500)
      await page.screenshot({ path: join(output, `mode-bypass-notice-${colorScheme}.png`) })
    }
    await page.emulateMedia({ colorScheme: 'light' })
    // Find counts the notice drawn over the composer, which carries its entry's id so Find can jump to it, and
    // counts nothing once bypass is left and the notice is no longer drawn.
    const find = page.getByRole('searchbox', { name: 'Find in conversation' })
    // Waits, with a deadline, for the status Find should settle on, and returns what it shows then, so a
    // slow count is waited for and a wrong one is named in the assertion.
    const findCount = async (query, expected) => {
      if (!(await find.isVisible())) {
        await page.keyboard.press(process.platform === 'darwin' ? 'Meta+F' : 'Control+F')
        await find.waitFor()
      }
      await find.fill(query)
      await page.waitForFunction(
        (wanted) => (document.querySelector('.find-count')?.textContent ?? '').trim() === wanted,
        expected,
        { timeout: 5000 },
      ).catch(() => undefined)
      return ((await page.locator('.find-count').textContent({ timeout: 1000 }).catch(() => null)) ?? '').trim()
    }
    assert.equal(await findCount('auto-vetting', '1 of 1'), '1 of 1', 'Find counts the notice over the composer')
    assert.equal(await page.locator('[data-test="mode-notice"]').getAttribute('data-entry-id') !== null, true, 'the notice is a target Find can jump to')
    await find.press('Escape')
    await cycleTo('ask')
    assert.equal(await notices.count(), 0, 'a fresh session out of bypass does not say that it is on')
    assert.equal(await findCount('auto-vetting', 'No matches'), 'No matches', 'Find counts a notice nothing draws')
    await find.press('Escape')
    // From the first message on the notice is a line of the transcript, on the notes' left edge.
    for (const wanted of ['acceptEdits', 'plan', 'auto', 'bypass']) await cycleTo(wanted)
    await page.locator(COMPOSER_INPUT).fill('Say hello')
    await page.locator(COMPOSER_SEND).click()
    await page.locator(ASSISTANT_BUBBLE).waitFor()
    assert.equal(await page.locator('.transcript.fresh').count(), 0, 'a message ends the fresh session')
    assert.equal(await notices.count(), 2, 'each step into bypass is a line')
    await asNotes(true)
    for (const colorScheme of ['light', 'dark']) {
      await page.emulateMedia({ colorScheme })
      await page.waitForTimeout(500)
      await page.screenshot({ path: join(output, `mode-bypass-notice-transcript-${colorScheme}.png`) })
    }
    await cycleTo('ask')
    assert.equal(await notices.count(), 2, 'leaving bypass says nothing')
  })

  console.log(`PASS: accepting edits writes with no card and still asks about a command, the control works while a turn runs, planning writes nothing and asks nothing, a refused write keeps its path in view and is listed as refused, the menu shortcut walks from planning through auto and bypass back to asking, bypass writes and runs with no card, and bypass is absent where a settings file makes it unreachable. Screenshots in ${output}/mode-*.png`)
} catch (error) {
  if (page) await page.screenshot({ path: join(output, 'mode-failure.png') }).catch(() => undefined)
  throw error
} finally {
  await app?.close()
  await new Promise((resolve) => service.close(resolve))
  rmSync(root, { recursive: true, force: true })
}
