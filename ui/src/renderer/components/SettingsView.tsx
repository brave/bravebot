import { useCallback, useEffect, useRef, useState } from 'react'
import type { Appearance } from '../../shared/theme'
import { t } from '../i18n'
import { Navigation, NavigationItem, type IconName } from '../nala'
import { AgentSettings } from './AgentSettings'
import { Connectors } from './Connectors'
import { GeneralSettings } from './GeneralSettings'
import { IconButton } from './IconButton'
import { Plugins } from './Plugins'
import { ProvidersSettings } from './ProvidersSettings'
import { Schedules } from './Schedules'

export type SettingsPage = 'general' | 'providers' | 'connectors' | 'plugins' | 'schedules' | 'agent'

// `label` names the page in the list; `title` and `subtitle` head the page and are read in the
// window's language where a page has been moved to the catalog.
const PAGES: readonly { id: SettingsPage; label: string; icon: IconName; title: () => string; subtitle: () => string }[] = [
  { id: 'general', label: 'General', icon: 'settings', title: () => t.uiSettingsGeneral(), subtitle: () => t.uiSettingsGeneralExplained() },
  { id: 'providers', label: 'Providers', icon: 'robot', title: () => 'Providers', subtitle: () => 'Models and providers' },
  { id: 'connectors', label: 'Connectors', icon: 'plug', title: () => 'Connectors', subtitle: () => 'MCP servers that give the model tools for your accounts and services' },
  { id: 'plugins', label: 'Plugins', icon: 'browser-extensions', title: () => 'Plugins', subtitle: () => 'Skills, agent definitions, hooks and servers installed together from one source' },
  { id: 'schedules', label: 'Schedules', icon: 'clock', title: () => 'Schedules', subtitle: () => 'Recurring runs started by the system scheduler and their recent outcomes' },
  { id: 'agent', label: 'Agent settings', icon: 'product-brave-leo', title: () => 'Agent settings', subtitle: () => 'Configuration and automation for this app' },
]

/**
 * The app's settings, in place of the chat view: a list of pages on the left and the chosen page
 * beside it.
 *
 * Unsaved hook edits are asked about before the page is left, the question the dialog used to ask
 * when it was closed.
 */
export function SettingsView({ page, onPage, onBack, session, chosen, running, onAppearance, onTipOfTheDayChanged, onChanged, onAccountsChanged }: {
  page: SettingsPage
  onPage: (page: SettingsPage) => void
  onBack: () => void
  session?: string
  chosen: Appearance
  /** A turn is running in the session shown, which a restart would end. */
  running: boolean
  onAppearance: (appearance: Appearance) => void
  onTipOfTheDayChanged?: (enabled: boolean) => void
  onChanged: () => void
  /** A sign-in, a key or a sign-out on the Providers page changed the accounts, as no other page does. */
  onAccountsChanged: () => void
}): React.JSX.Element {
  const dirty = useRef(false)
  const onDirty = useCallback((value: boolean) => { dirty.current = value }, [])
  const leave = useCallback((then: () => void) => {
    if (!dirty.current || window.confirm('Discard unsaved hook changes?')) {
      dirty.current = false
      then()
    }
  }, [])
  const back = useCallback(() => leave(onBack), [leave, onBack])
  // The page shown, which follows `page` only through `leave`: a menu can change `page` directly,
  // and that is asked about the same as a click here.
  const [shown, setShown] = useState(page)
  useEffect(() => {
    if (page === shown) return
    if (!dirty.current || window.confirm('Discard unsaved hook changes?')) {
      dirty.current = false
      setShown(page)
    } else onPage(shown)
  }, [page, shown, onPage])
  /** Set by a page that has somewhere inside it to go back to, and cleared when it is at its top. */
  const [inner, setInner] = useState<(() => void) | null>(null)
  const onInner = useCallback((step: (() => void) | null) => setInner(() => step), [])
  useEffect(() => {
    const keys = (event: KeyboardEvent) => {
      if (event.key !== 'Escape' || event.defaultPrevented) return
      if (document.querySelector('[role="dialog"]') || menuOpen()) return
      event.preventDefault()
      if (inner) inner()
      else back()
    }
    document.addEventListener('keydown', keys)
    return () => document.removeEventListener('keydown', keys)
  }, [back, inner])

  const current = PAGES.find((each) => each.id === shown) ?? PAGES[0]!

  return (
    <div className="settings-view" data-test="settings-view">
      <div className="settings-nav">
        <div className="settings-nav-titlebar" />
        <Navigation className="settings-navigation" aria-label="Settings">
          <div className="settings-nav-list">
            {PAGES.map((each) => (
              <NavigationItem key={each.id} outsideList icon={each.icon} isCurrent={each.id === shown}
                aria-current={each.id === shown ? 'page' : undefined} data-test={`settings-page-${each.id}`}
                onClick={() => { if (each.id !== shown) leave(() => onPage(each.id)) }}>
                {each.label}
              </NavigationItem>
            ))}
          </div>
          <div slot="actions" className="settings-nav-foot">
            <NavigationItem outsideList icon="arrow-left" className="settings-back" onClick={back} data-test="settings-back">
              Back to BraveBot
            </NavigationItem>
          </div>
        </Navigation>
      </div>
      <main className="settings-main" aria-labelledby="settings-title">
        <header className="settings-head">
          <div className="drag" />
          <div className="settings-crumbs">
            {inner && <IconButton icon="arrow-left" label="Back" tooltip="Back" shortcut="⎋" size="tiny" onClick={inner} data-test="settings-inner-back" />}
            <span className="settings-crumb">{t.uiSettings()}</span>
            <span className="settings-crumb-sep" aria-hidden="true">/</span>
            <span className="settings-crumb current" data-test="settings-crumb-current">{current.title()}</span>
          </div>
        </header>
        <div className="settings-scroll">
          <div className="settings-page">
            <h1 id="settings-title">{current.title()}</h1>
            <p className="settings-subtitle" data-test="settings-subtitle">{current.subtitle()}</p>
            {shown === 'agent'
              ? <AgentSettings session={session} onChanged={onChanged} onDirty={onDirty} />
              : shown === 'providers'
                ? <ProvidersSettings session={session} onChanged={() => { onChanged(); onAccountsChanged() }} />
                : shown === 'connectors'
                  ? <Connectors onBack={onInner} />
                : shown === 'plugins'
                  ? <Plugins />
                : shown === 'schedules'
                  ? <Schedules />
                : <GeneralSettings chosen={chosen} running={running} onAppearance={onAppearance} onTipOfTheDayChanged={onTipOfTheDayChanged} />}
          </div>
        </div>
      </main>
    </div>
  )
}

/**
 * Whether a Leo menu or dropdown list is open, which closes on the same Escape itself.
 *
 * A dropdown keeps its list in the page while it is closed, inside a `hidden` wrapper, so finding
 * the list is not enough.
 */
function menuOpen(): boolean {
  return [...document.querySelectorAll('leo-buttonmenu, leo-dropdown')]
    .some((menu) => menu.shadowRoot?.querySelector('[role="menu"]')?.checkVisibility() === true)
}
