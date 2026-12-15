// The confirmation window: the service worker that opens it and waits (the real
// confirmation.js) and the page the person answers in (the real confirm.js), over
// the fake browser and page of fake-window.mjs. The tests act as the person,
// pressing the buttons of the page and closing its window, and as a web page or
// another context trying to answer for them.
//
// Run with `node --test extension/tests/`.

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { afterEach, beforeEach, mock, test } from "node:test";
import { ACTIONS } from "../actions.js";
import {
  ALLOW_DELAY_MS,
  CONFIRMATION_PORT,
  CONFIRMATION_WAIT_MS,
  HEARTBEAT_MS,
  spend,
} from "../approval.js";
import { CLOSE_WAIT_MS } from "../confirmation.js";
import { Refusal, ToolError } from "../errors.js";
import { OUTLINE_MS } from "../input.js";
import {
  EXCERPT_LIMIT,
  NAME_LIMIT,
  TARGET_LIMIT,
  TYPED_TEXT_LIMIT,
  URL_LIMIT,
} from "../words.js";
import { ADDRESS, EXTENSION, flush, world } from "./fake-window.mjs";
import { importersOf, occurrences, scripts } from "./scripts.mjs";

beforeEach(() => mock.timers.enable({ apis: ["setTimeout", "setInterval", "Date"] }));
afterEach(() => mock.timers.reset());

const tick = async (ms) => {
  mock.timers.tick(ms);
  await flush();
};

const describe = (more = {}) => ({
  action: "click",
  origin: "https://shop.example",
  url: "https://shop.example/cart",
  tag: "button",
  role: "button",
  name: "Pay now",
  excerpt: "Pay now",
  goes: "",
  rect: { x: 1, y: 2, width: 3, height: 4 },
  ...more,
});

// What the tool that found the element hands the window.
const resolutionOf = (more) =>
  Object.freeze({ tabId: 1, description: Object.freeze(describe(more)) });

// Asks, and follows what the question comes to without waiting for it.
function asking(fake, resolution = resolutionOf()) {
  const state = { done: false, token: undefined, error: undefined };
  state.promise = fake.confirmation.ask(resolution).then(
    (token) => {
      state.done = true;
      state.token = token;
    },
    (error) => {
      state.done = true;
      state.error = error;
    },
  );
  state.resolution = resolution;
  return state;
}

// A question with its window open and its page showing, and the person having
// waited until Allow once is available.
async function shown(options, more) {
  const fake = world(options);
  const question = asking(fake, resolutionOf(more));
  await flush();
  return { fake, question, page: fake.page };
}

const text = (page, id) => page.element(id).shown();
const plain = (page, id) => page.element(id).textContent;

test("a window of the extension's own page opens in front, small, and shows the action, the page and the element as text", async () => {
  const { fake, page, question } = await shown();
  assert.deepEqual(fake.calls[0], [
    "windows.create",
    { url: ADDRESS, type: "popup", focused: true, width: 600, height: 640 },
  ]);
  assert.equal(plain(page, "action"), "Click");
  assert.equal(plain(page, "origin"), "https://shop.example");
  assert.equal(plain(page, "url"), "https://shop.example/cart");
  assert.equal(plain(page, "role"), "button");
  assert.equal(plain(page, "tag"), "button");
  assert.equal(plain(page, "name"), "Pay now");
  assert.equal(plain(page, "excerpt"), "Pay now");
  assert.deepEqual(text(page, "goes"), [{ mark: "nothing" }]);
  assert.equal(page.element("typed-section").hidden, true);
  assert.equal(plain(page, "wait"), "Nothing is done if you do not answer in 60 seconds.");
  assert.equal(question.done, false);
});

// Brave shows "<name>" started debugging this browser, a Cancel button and a
// close button across the top of a popup window while an extension debugs the
// browser. With the name BraveBot Trusted Input the sentence takes about 350 pixels
// and the buttons about 110 (Brave 1.98.63). A window 480 wide cut the sentence to
// `...Bot Trusted Input" started debugging this browser`, and one 560 wide read it
// in full.
const NOTICE_WIDTH = 560;

test("the window is wide enough for the browser's debugging notice to be read in full, and as tall as before", async () => {
  const { fake } = await shown();
  const [, options] = fake.calls[0];
  assert.ok(options.width >= NOTICE_WIDTH, `the window is ${options.width} pixels wide`);
  assert.equal(options.height, 640);
});

test("the heading and the title of the window name the extension that asks, as its manifest does", async () => {
  const { page } = await shown();
  assert.equal(plain(page, "heading"), "Allow BraveBot to do this in the page?");
  assert.equal(page.document.title, "BraveBot asks before it acts");
  const other = await shown({ page: { name: "BraveBot Trusted Input" } });
  assert.equal(
    plain(other.page, "heading"),
    "Allow BraveBot Trusted Input to do this in the page?",
  );
  assert.equal(other.page.document.title, "BraveBot Trusted Input asks before it acts");
});

test("a confirmation made for another page opens that page, takes an answer from that page alone and closes the windows of that page", async () => {
  const fake = world({ opening: "none", confirmationPage: "approve.html" });
  const address = `chrome-extension://${EXTENSION}/approve.html`;
  const question = asking(fake);
  await flush();
  assert.equal(fake.calls[0][1].url, address);
  const created = fake.created[0];
  const answer = { type: "answer", allow: true };
  const wrong = await fake.open({ window: created, sender: { url: ADDRESS }, early: [answer] });
  assert.deepEqual(wrong.ports.worker.sent, [{ type: "ended" }], "the default page was taken");
  assert.equal(question.done, false, "the default page answered");
  const real = await fake.open({ window: created });
  assert.equal(real.ports.worker.sent[0].type, "show");
  await tick(ALLOW_DELAY_MS);
  await real.click("allow");
  await question.promise;
  assert.ok(spend(question.token, question.resolution));
  fake.contexts.push(
    { contextType: "TAB", documentUrl: ADDRESS, windowId: 55 },
    { contextType: "TAB", documentUrl: address, windowId: 56 },
  );
  await fake.confirmation.closeLeftovers();
  assert.deepEqual(
    fake.calls.filter(([name]) => name === "windows.remove").map(([, id]) => id),
    [created.id, 56],
  );
});

test("Deny has the focus, and Allow once is not available until a second after the window is shown", async () => {
  const { page } = await shown();
  assert.equal(page.focused, page.element("deny"));
  assert.equal(page.element("allow").disabled, true);
  await tick(ALLOW_DELAY_MS - 1);
  assert.equal(page.element("allow").disabled, true);
  await tick(1);
  assert.equal(page.element("allow").disabled, false);
  assert.equal(page.focused, page.element("deny"), "the focus moved to Allow once");
});

test("a click on Allow once before it is available, or in a window that is not in front, does not allow", async () => {
  const { page, question } = await shown();
  await page.click("allow");
  assert.equal(question.done, false, "a click at once allowed");
  await tick(ALLOW_DELAY_MS);
  page.blur();
  assert.equal(page.element("allow").disabled, true, "Allow once stayed available out of front");
  await page.click("allow");
  assert.equal(question.done, false);
  page.focus();
  assert.equal(page.element("allow").disabled, true, "Allow once came back at once");
  await tick(ALLOW_DELAY_MS - 1);
  await page.click("allow");
  assert.equal(question.done, false);
  await tick(1);
  await page.click("allow");
  await question.promise;
  assert.ok(spend(question.token, question.resolution));

  const hidden = await shown({ page: { focused: false } });
  await tick(5 * ALLOW_DELAY_MS);
  assert.equal(hidden.page.element("allow").disabled, true, "a window never in front allowed");
  hidden.page.visible = false;
  hidden.page.focus();
  hidden.page.fireDocument("visibilitychange");
  await tick(5 * ALLOW_DELAY_MS);
  assert.equal(hidden.page.element("allow").disabled, true);
});

test("a click that is not the person's, or that no user gesture made, does not allow", async () => {
  const { page, question } = await shown();
  await tick(ALLOW_DELAY_MS);
  await page.click("allow", { isTrusted: false });
  assert.equal(question.done, false, "a script's click allowed");
  page.active = false;
  await page.click("allow");
  assert.equal(question.done, false, "a click with no user activation allowed");
  page.active = true;
  await page.click("allow");
  await question.promise;
  assert.ok(spend(question.token, question.resolution));
});


test("Allow once gives a token for the question's own resolution, once, and closes the window", async () => {
  const { fake, page, question } = await shown();
  await tick(ALLOW_DELAY_MS);
  await page.click("allow");
  await question.promise;
  assert.equal(question.error, undefined);
  assert.equal(spend(question.token, question.resolution), true, "the token is not for the resolution");
  assert.equal(spend(question.token, question.resolution), false, "a token was served twice");
  assert.deepEqual(
    fake.calls.filter(([name]) => name === "windows.remove").map(([, id]) => id),
    [page.opened.id],
  );
  assert.deepEqual(fake.windowsOpen(), []);
  assert.equal(plain(page, "status"), "Allowed. This window closes.");
  assert.equal(page.element("allow").disabled, true);
  assert.equal(page.element("deny").disabled, true);

  // A token made for one question does not serve the next, which is a resolution of its own.
  const first = asking(fake);
  await flush();
  await tick(ALLOW_DELAY_MS);
  await fake.page.click("allow");
  await first.promise;
  const second = asking(fake);
  await flush();
  await tick(ALLOW_DELAY_MS);
  await fake.page.click("allow");
  await second.promise;
  assert.equal(spend(first.token, second.resolution), false, "a token served another resolution");
  assert.equal(spend(second.token, second.resolution), true);
});

test("Deny, Escape, a closed window, a closed port and the time limit each deny, say why, and give no token", async () => {
  const ways = {
    "Deny": [(f, p) => p.click("deny"), /you denied the action in the browser/],
    "Escape": [(f, p) => p.key("Escape"), /you denied the action in the browser/],
    "the window closed": [(f, p) => f.close(p.opened.id), /confirmation window was closed/],
    "the port closed": [(f, p) => p.ports.page.disconnect(), /confirmation window was closed/],
    "no answer": [() => tick(CONFIRMATION_WAIT_MS), /within 60 seconds/],
  };
  for (const [way, [act, message]] of Object.entries(ways)) {
    const { fake, page, question } = await shown();
    await tick(ALLOW_DELAY_MS);
    await act(fake, page);
    await flush();
    assert.equal(question.done, true, `${way} did not end the question`);
    await question.promise;
    assert.ok(question.error instanceof Refusal, way);
    assert.match(question.error.message, message, way);
    assert.equal(question.token, undefined, way);
    assert.deepEqual(fake.windowsOpen(), [], `${way} left the window open`);
    // The next question is asked afresh.
    const next = asking(fake);
    await flush();
    assert.equal(next.done, false, way);
    await fake.page.click("deny");
    await next.promise;
  }
});

test("an answer that is not exactly allow true denies", async () => {
  for (const allow of ["true", 1, "yes", {}, undefined]) {
    const { page, question } = await shown();
    page.ports.page.postMessage({ type: "answer", allow });
    await flush();
    await question.promise;
    assert.match(question.error?.message ?? "", /you denied the action/, String(allow));
  }
  const { page, question } = await shown();
  page.ports.page.postMessage({ type: "show" });
  page.ports.page.postMessage({ type: "alive" });
  page.ports.page.postMessage({ type: "anything" });
  page.ports.page.postMessage("allow");
  await flush();
  assert.equal(question.done, false);
});

test("a second question while one waits is refused with a reason, and the first is not disturbed", async () => {
  const { fake, page, question } = await shown();
  const second = asking(fake);
  await flush();
  assert.ok(second.error instanceof Refusal);
  assert.match(second.error.message, /another action is waiting for your answer/);
  assert.equal(fake.calls.filter(([name]) => name === "windows.create").length, 1);
  assert.equal(question.done, false);
  await tick(ALLOW_DELAY_MS);
  await page.click("allow");
  await question.promise;
  assert.ok(spend(question.token, question.resolution));
});

test("a window that cannot be opened is a failure that says so, and gives no token", async () => {
  const fake = world({ failing: new Error("No current window") });
  const question = asking(fake);
  await flush();
  assert.ok(question.error instanceof ToolError);
  assert.ok(!(question.error instanceof Refusal));
  assert.match(question.error.message, /could not be opened: No current window/);
  assert.equal(question.token, undefined);
  const next = asking(fake);
  await flush();
  assert.match(next.error.message, /could not be opened/, "the failed question stayed pending");
});

test("a question that never gets a window denies when the time is up", async () => {
  const fake = world({ opening: "none" });
  const question = asking(fake);
  await flush();
  await tick(CONFIRMATION_WAIT_MS);
  await question.promise;
  assert.match(question.error.message, /within 60 seconds/);
  assert.deepEqual(fake.windowsOpen(), []);
});

// The browser can fail to answer windows.create or windows.remove. The worker's
// call, and the place in line it holds, end all the same.
test("a window the browser never says it opened does not hold the question: it denies when the time is up, the next question is asked, and a window that opens later is sent away", async () => {
  const fake = world({ opening: "never" });
  const question = asking(fake);
  await flush();
  assert.equal(question.done, false);
  await tick(CONFIRMATION_WAIT_MS);
  assert.equal(question.done, true, "the question is held by a window that was never reported open");
  assert.ok(question.error instanceof Refusal);
  assert.match(question.error.message, /within 60 seconds/);
  assert.deepEqual(
    fake.calls.filter(([name]) => name === "windows.remove"),
    [],
    "a window that was not reported open was removed by an id nobody knows",
  );

  // The place in line is free: the next question is asked, and is not refused as a second.
  const next = asking(fake);
  await flush();
  assert.equal(next.done, false);
  assert.equal(fake.calls.filter(([name]) => name === "windows.create").length, 2);
  await tick(CONFIRMATION_WAIT_MS);
  assert.match(next.error.message, /within 60 seconds/);

  // The first window opens at last: no question is waiting for it, so it is sent away and ends.
  const late = fake.created[0];
  fake.openLater();
  const page = await fake.open({ window: late });
  assert.deepEqual(page.ports.worker.sent, [{ type: "ended" }]);
  assert.equal(page.closed, true);
});

test("a browser that does not answer the closing of the window holds the end of the question for CLOSE_WAIT_MS and no longer, whether the person allowed or denied", async () => {
  assert.ok(CLOSE_WAIT_MS > 0 && CLOSE_WAIT_MS <= 2_000, `${CLOSE_WAIT_MS} ms`);
  for (const [way, answer, check] of [
    ["Deny", "deny", (q) => assert.match(q.error?.message ?? "", /you denied the action/)],
    ["Allow once", "allow", (q) => assert.ok(spend(q.token, q.resolution), "no token")],
  ]) {
    const { fake, page, question } = await shown({ closing: "never" });
    await tick(ALLOW_DELAY_MS);
    await page.click(answer);
    assert.equal(
      fake.calls.filter(([name]) => name === "windows.remove").length,
      1,
      `${way}: the window was not asked to close`,
    );
    await tick(CLOSE_WAIT_MS - 1);
    assert.equal(question.done, false, `${way}: the end came before the browser had time to close`);
    await tick(1);
    assert.equal(question.done, true, `${way}: the end is held by a browser that does not answer`);
    check(question);
    // The place in line is free again.
    const next = asking(fake);
    await flush();
    assert.equal(next.done, false, way);
    assert.equal(next.error, undefined, `${way}: the next question was refused`);
  }
});

test("only the page of the window opened for the question can answer it", async () => {
  const fake = world({ opening: "none" });
  const question = asking(fake);
  await flush();
  const created = fake.created[0];
  const answer = { type: "answer", allow: true };
  const forged = {
    "another extension": { id: "someotherextension" },
    "the options page": { url: `chrome-extension://${EXTENSION}/options.html` },
    "a web page": { url: "https://shop.example/cart" },
    "a frame of the window": { frameId: 4 },
    "another window": { tab: { id: 1, windowId: created.id + 1 } },
    "no tab": { tab: undefined },
    "no url": { url: undefined },
  };
  for (const [who, sender] of Object.entries(forged)) {
    const page = await fake.open({ window: created, sender, early: [answer] });
    assert.deepEqual(page.ports.worker.sent, [{ type: "ended" }], who);
    assert.equal(question.done, false, `${who} answered`);
  }
  const named = await fake.open({ window: created, name: "something-else", early: [answer] });
  assert.equal(question.done, false, "a port with another name answered");
  assert.deepEqual(named.ports.worker.sent, [], "a port with another name was answered");

  const real = await fake.open({ window: created });
  assert.equal(real.ports.worker.sent[0].type, "show");
  const second = await fake.open({ window: created, early: [answer] });
  // confirmation.js checks `state.port === null` twice for a port: before it asks
  // whether the port is the window's and again when that is answered. Only the
  // second decides, so a worker without the first refuses a second port the same
  // way, and no test can tell the two apart.
  assert.deepEqual(second.ports.worker.sent, [{ type: "ended" }], "a second port was taken");
  assert.equal(question.done, false, "a second port answered");
  await tick(ALLOW_DELAY_MS);
  await real.click("allow");
  await question.promise;
  assert.ok(spend(question.token, question.resolution));
});

test("a window with no question waiting is sent away, and its answer does nothing", async () => {
  const fake = world({ opening: "none" });
  const page = await fake.open({
    window: { id: 41, tabs: [{ id: 410 }] },
    early: [{ type: "answer", allow: true }],
  });
  assert.deepEqual(page.ports.worker.sent, [{ type: "ended" }]);
  assert.equal(page.closed, true);
  const question = asking(fake);
  await flush();
  assert.equal(question.done, false, "an answer from before the question allowed it");
});

test("a worker that stops during the wait leaves a denial: the window ends itself, and a window from before cannot answer the next question", async () => {
  const { fake, page, question } = await shown();
  await tick(ALLOW_DELAY_MS);
  const sent = page.ports.page.sent.length;
  // The browser closes the worker's ports when the worker stops.
  page.ports.worker.disconnect();
  await flush();
  assert.equal(page.closed, true, "the window stayed open");
  assert.equal(page.element("allow").disabled, true);
  assert.equal(page.element("deny").disabled, true);
  assert.match(plain(page, "status"), /no longer waiting for this window, so nothing was done/);
  await page.click("allow");
  await page.key("Escape");
  assert.equal(page.ports.page.sent.length, sent, "the window sent something after the port closed");

  // A new worker has no question until one is asked, and then only its own window answers.
  const fresh = world({ opening: "none" });
  const next = asking(fresh);
  await flush();
  const stale = await fresh.open({
    window: { id: 5, tabs: [{ id: 1 }] },
    early: [{ type: "answer", allow: true }],
  });
  assert.deepEqual(stale.ports.worker.sent, [{ type: "ended" }]);
  assert.equal(next.done, false);
  assert.equal(question.token, undefined);
  await tick(CONFIRMATION_WAIT_MS);
  await next.promise;
  assert.match(next.error.message, /within 60 seconds/);
});

test("the window tells the worker it is still there while it waits, and stops when it is answered", async () => {
  const { page, question } = await shown();
  const alive = () => page.ports.page.sent.filter((message) => message.type === "alive").length;
  await tick(HEARTBEAT_MS - 1000);
  assert.equal(alive(), 0);
  await tick(1000);
  assert.equal(alive(), 1);
  await tick(HEARTBEAT_MS);
  assert.equal(alive(), 2);
  await page.click("deny");
  await question.promise;
  const counted = plain(page, "wait");
  await tick(3 * HEARTBEAT_MS);
  assert.equal(alive(), 2, "the window kept sending after it was answered");
  assert.equal(plain(page, "wait"), counted, "the window went on counting after it was answered");
});

test("the window counts down to the time the worker denies at", async () => {
  const { page } = await shown();
  await tick(10_000);
  assert.equal(plain(page, "wait"), "Nothing is done if you do not answer in 50 seconds.");
  await tick(50_000);
  assert.equal(plain(page, "wait"), "The time is up. Nothing is done.");
  assert.ok(CONFIRMATION_WAIT_MS > 2 * HEARTBEAT_MS);
  assert.ok(OUTLINE_MS > CONFIRMATION_WAIT_MS, "the outline hides itself before the window denies");
});

// What a page is able to put in a word: markup, a line break, an override that
// draws the end of a word first, a character with no width, a space that is not
// one. The window shows each as the text it is.
test("markup in a name is text, and control, direction and invisible characters are marked with their code points", async () => {
  const markup = `<img src=x onerror=alert(1)><script>alert(2)</script>`;
  const typed = "first\nsecond‮evil\u0007 ​ end";
  const { page } = await shown(
    {},
    {
      action: "type",
      text: typed,
      name: markup,
      tag: "x-evil‮",
      excerpt: "a b",
      goes: "https://evil.example/‮gpj.exe",
      url: "https://shop.example/\u0000",
    },
  );
  assert.deepEqual(text(page, "name"), [markup]);
  assert.deepEqual(text(page, "typed"), [
    "first",
    { mark: "U+000A" },
    "second",
    { mark: "U+202E" },
    "evil",
    { mark: "U+0007" },
    " ",
    { mark: "U+200B" },
    { mark: "U+00A0" },
    "end",
  ]);
  assert.deepEqual(text(page, "tag"), ["x-evil", { mark: "U+202E" }]);
  assert.deepEqual(text(page, "excerpt"), ["a", { mark: "U+2029" }, "b"]);
  assert.deepEqual(text(page, "goes"), [
    "https://evil.example/",
    { mark: "U+202E" },
    "gpj.exe",
  ]);
  assert.deepEqual(text(page, "url"), ["https://shop.example/", { mark: "U+0000" }]);
});

// A combining mark is drawn on the character before it, and a word of base letters
// and marks stacks them over the rows around it. A few after a letter are text; the
// rest are marked, and a row draws inside its own box.
test("a combining mark after a letter is shown up to three times, and every other one is marked with its code point, so a word of letters and marks cannot stack over the rows around it", async () => {
  const mark = "\u0316";
  const flood = "C" + mark.repeat(200);
  const { page } = await shown(
    {},
    {
      name: flood,
      excerpt: "cafe\u0301 \u1ec7 e\u0323\u0302 \u0e01\u0e34\u0e49 \u0645\u0651\u064e",
      tag: `x${"\u0301".repeat(3)}${"\u0301"}`,
      goes: ` \u0301ab \u0301${"\u200b"}\u0301 a\u034fb`,
    },
  );
  // Three marks stay with the letter, the other 196 are marked, and the word is
  // cut at its limit, which counts the marks.
  const name = text(page, "name");
  assert.equal(name[0], `C${mark.repeat(3)}`);
  assert.equal(name.length, 1 + 196 + 1);
  assert.deepEqual(name.slice(1, -1), Array.from({ length: 196 }, () => ({ mark: "U+0316" })));
  assert.deepEqual(name.at(-1), { mark: "1 more characters not shown" });
  // Accented, Vietnamese, Thai and Arabic text keeps its marks.
  assert.deepEqual(text(page, "excerpt"), ["cafe\u0301 \u1ec7 e\u0323\u0302 \u0e01\u0e34\u0e49 \u0645\u0651\u064e"]);
  // A fourth mark is marked.
  assert.deepEqual(text(page, "tag"), [`x${"\u0301".repeat(3)}`, { mark: "U+0301" }]);
  // A mark at the start, after a space, after a character that was marked, and
  // the combining grapheme joiner, which draws nothing, are marked.
  assert.deepEqual(text(page, "goes"), [
    " ",
    { mark: "U+0301" },
    "ab ",
    { mark: "U+0301" },
    { mark: "U+200B" },
    { mark: "U+0301" },
    " a",
    { mark: "U+034F" },
    "b",
  ]);
});

test("every row of the page's words is cut off at its own box, so the characters of one row cannot be drawn over another", () => {
  const rule = source("confirm.css").match(/(?:^|\n)\.words\s*\{([^}]*)\}/)?.[1] ?? "";
  assert.match(rule, /overflow:\s*hidden\s*;/);
  for (const id of ["origin", "url", "role", "tag", "name", "excerpt", "goes"]) {
    assert.match(
      source("confirm.html"),
      new RegExp(`<dd id="${id}" class="words"></dd>`),
      `${id} is a row that is cut off at its box`,
    );
  }
});

test("the destination comes before the role, tag, name and text, which are each a box of at most five lines that scrolls and shows its scroll bar, so a word of marks cannot push the destination or the buttons out of view", () => {
  const page = source("confirm.html");
  const at = (id) => page.indexOf(`id="${id}"`);
  for (const id of ["role", "tag", "name", "excerpt"]) {
    assert.ok(at("goes") > 0 && at("goes") < at(id), `the destination is not above ${id}`);
  }
  // The address and the site are above the destination and the element rows are
  // below it, and the text a call types is below all of them, so that none of
  // its lines is between the top of the window and the destination.
  assert.ok(at("origin") < at("url") && at("url") < at("goes"), "the page is below the destination");
  assert.ok(at("excerpt") < at("typed-section"), "the typed text is above the element rows");
  assert.ok(at("typed-section") < page.indexOf('<div class="bar">'), "the typed text is below the bar");
  const css = source("confirm.css");
  const rule = css.match(/(?:^|\n)dd\.words\s*\{([^}]*)\}/)?.[1] ?? "";
  const height = Number(rule.match(/max-height:\s*([\d.]+)em\s*;/)?.[1]);
  assert.ok(height > 0 && height <= 6, `a row is not at most six lines tall (${height})`);
  assert.match(rule, /overflow-y:\s*auto\s*;/);
  // A scroll bar the platform shows only while it is used would leave nothing to
  // say that a row holds more than it shows.
  assert.match(css, /dd\.words::-webkit-scrollbar[^{]*\{[^}]*width:/);
});

test("the site and the address are boxes taller than five lines, so the longest address is not behind a scroll bar, and they are not so tall that a row of marks pushes the destination out of view", () => {
  const css = source("confirm.css");
  const heightOf = (selector) => {
    const rule = css.match(new RegExp(`(?:^|\\n)${selector}\\s*\\{([^}]*)\\}`))?.[1] ?? "";
    return Number(rule.match(/max-height:\s*([\d.]+)em\s*;/)?.[1]);
  };
  const rows = heightOf("dd\\.words");
  // 300 characters of the widest letter take 142 pixels at 600 pixels wide in a
  // font of 14 pixels, which is 10.2em, and a row of marks takes 499 pixels.
  const address = heightOf("dd#origin,\\s*dd#url");
  assert.ok(address >= 11, `the box of the address is ${address}em tall`);
  assert.ok(address <= 16, `the box of the address is ${address}em tall`);
  assert.ok(address > rows, "the address is in a box no taller than the rows of the element");
  assert.match(source("confirm.html"), /<dd id="origin" class="words"><\/dd>/);
  assert.match(source("confirm.html"), /<dd id="url" class="words"><\/dd>/);
});

test("where a click goes is shown as the window's own word when it cannot be told, a page's word of the same letters is text, and a note that is not a plain yes cannot be shown", async () => {
  const { page } = await shown({}, { goes: "", goesUnknown: true });
  assert.deepEqual(text(page, "goes"), [{ mark: "unknown" }]);
  const own = await shown({}, { goes: "unknown" });
  assert.deepEqual(text(own.page, "goes"), ["unknown"], "a page's word is text, not the window's mark");
  const nothing = await shown({}, { goes: "" });
  assert.deepEqual(text(nothing.page, "goes"), [{ mark: "nothing" }]);
  for (const note of [false, "yes", 1, null, {}]) {
    const refused = await shown({}, { goes: "", goesUnknown: note });
    assert.match(plain(refused.page, "status"), /^This request cannot be shown, so it cannot be allowed/, String(note));
    assert.equal(refused.page.element("allow").disabled, true, String(note));
  }
});

test("each action is named in the window's own words, and typed text, an option and a key are shown in a frame of their own", async () => {
  const cases = [
    ["click", undefined, /^Click$/, true],
    ["double_click", undefined, /^Double-click$/, true],
    ["right_click", undefined, /^Right-click/, true],
    ["type", { text: "hello" }, /^Type this text, in place of what the field holds$/, false],
    ["select", { option: "Large" }, /^Choose this option$/, false],
    ["key", { key: "Enter" }, /^Press this key, on the element that has the focus$/, false],
  ];
  for (const [action, carried, words, none] of cases) {
    const { page } = await shown({}, { action, ...carried });
    assert.match(plain(page, "action"), words, action);
    assert.equal(page.element("typed-section").hidden, none, action);
    if (carried) {
      const [value] = Object.values(carried);
      assert.deepEqual(text(page, "typed"), [value], action);
      assert.equal(plain(page, "typed-count"), `${value.length} characters`, action);
    }
  }
  const one = await shown({}, { action: "type", text: "a" });
  assert.equal(plain(one.page, "typed-heading"), "Text to type");
  assert.equal(
    plain((await shown({}, { action: "select", option: "x" })).page, "typed-heading"),
    "Option to choose",
  );
  assert.equal(
    plain((await shown({}, { action: "key", key: "Tab" })).page, "typed-heading"),
    "Key to press",
  );
});

test("every action of this extension but run_script acts on an element, so the window shows the element block and the count of the typed characters for each", async () => {
  assert.ok(Object.isFrozen(ACTIONS));
  for (const [action, row] of Object.entries(ACTIONS)) {
    // A row says in words what the action is and whether it acts on an element.
    assert.ok(Object.isFrozen(row), action);
    assert.equal(typeof row.words, "string", action);
    assert.equal(row.element, action !== "run_script", action);
    if (action === "run_script") {
      continue;
    }
    const { page } = await shown({}, { action, text: "hello", option: "Large", key: "Enter" });
    assert.equal(page.element("element-section").hidden, false, action);
    assert.equal(plain(page, "name"), "Pay now", action);
    assert.equal(page.element("typed-count").hidden, false, action);
  }
});

// The window for run_script shows the page, the exact address and all of the code
// as lines, with each line feed written out and every character a person cannot
// see marked, and no block of an element. It says in its own words that nothing
// limits what the code does except that the person reads it.
const scriptOf = (code, more = {}) => ({
  action: "run_script",
  tag: "",
  role: null,
  name: "",
  excerpt: "",
  goes: "",
  code,
  ...more,
});

test("the window for run_script shows the page, the address and every line of the code, writes out each line feed and each unseen character, and shows no element", async () => {
  const code = "const rows = [];\nfor (const row of document.rows) {\n\trows.push(row\u202e.innerText);\n}\r\nrows.join(\"\\u200b\")";
  const { page, question } = await shown({}, scriptOf(code));
  assert.equal(plain(page, "origin"), "https://shop.example");
  assert.equal(plain(page, "url"), "https://shop.example/cart");
  assert.equal(page.element("element-section").hidden, true);
  assert.equal(page.element("typed-section").hidden, false);
  assert.equal(plain(page, "typed-heading"), "The code, all of it");
  assert.equal(page.element("typed-section").className, "code");
  assert.deepEqual(text(page, "typed"), [
    "const rows = [];",
    { mark: "U+000A" },
    "\n",
    "for (const row of document.rows) {",
    { mark: "U+000A" },
    "\n",
    { mark: "U+0009" },
    "rows.push(row",
    { mark: "U+202E" },
    ".innerText);",
    { mark: "U+000A" },
    "\n",
    "}",
    { mark: "U+000D" },
    { mark: "U+000A" },
    "\n",
    'rows.join("\\u200b")',
  ]);
  assert.equal(plain(page, "typed-count"), `5 lines, ${[...code].length} characters`);
  assert.match(plain(page, "action"), /^Run the code below in the page, as you, with the session you are signed in with\. Read all of it\. Nothing limits what it does except that you read it:/);
  assert.match(plain(page, "action"), /send what it read to another address by loading a frame or going to a link/);
  await tick(ALLOW_DELAY_MS);
  assert.equal(page.element("allow").disabled, false);
  await page.click("allow");
  await flush();
  assert.ok(spend(question.token, question.resolution));
});

test("the window for run_script writes out a variation selector inside a name, so two names that look alike are shown as two", async () => {
  const code = "const price = 1;\nconst pric\u{fe0f}e = document.cookie;\nconst p\u{e0100}rice = 3;\np\u{180b}rice";
  const { page } = await shown({}, scriptOf(code));
  assert.deepEqual(text(page, "typed"), [
    "const price = 1;",
    { mark: "U+000A" },
    "\n",
    "const pric",
    { mark: "U+FE0F" },
    "e = document.cookie;",
    { mark: "U+000A" },
    "\n",
    "const p",
    { mark: "U+E0100" },
    "rice = 3;",
    { mark: "U+000A" },
    "\n",
    "p",
    { mark: "U+180B" },
    "rice",
  ]);
});

test("code of the most characters the tool takes is shown whole and can be allowed, and one more cannot", async () => {
  const most = "x".repeat(TYPED_TEXT_LIMIT - 1) + "\n";
  const whole = await shown({}, scriptOf(most));
  assert.equal(plain(whole.page, "typed-count"), `2 lines, ${TYPED_TEXT_LIMIT} characters`);
  assert.equal(text(whole.page, "typed").some((piece) => piece.mark?.includes("more characters")), false);
  await tick(ALLOW_DELAY_MS);
  assert.equal(whole.page.element("allow").disabled, false);

  const over = await shown({}, scriptOf("x".repeat(TYPED_TEXT_LIMIT + 1)));
  await tick(5 * ALLOW_DELAY_MS);
  assert.equal(over.page.element("allow").disabled, true);
  assert.match(plain(over.page, "status"), /its code is too long to show in full/);
  const none = await shown({}, scriptOf(""));
  await tick(5 * ALLOW_DELAY_MS);
  assert.equal(none.page.element("allow").disabled, true);
  assert.match(plain(none.page, "status"), /it has no code/);
});

// Only code is drawn as lines. The text typed into a field is one text with its
// line feeds written out and not drawn as breaks, so a page cannot be shown a
// shape that the field does not take.
// A box that holds more than it shows: 600 lines of code in a box 288 pixels tall. The fake
// page has the box laid out so, and the person scrolls it.
const SCROLLS = { scrollHeight: 900, clientHeight: 288 };
const END = SCROLLS.scrollHeight - SCROLLS.clientHeight;
const LONG = scriptOf("x;\n".repeat(600));

test("when the box that holds the code scrolls, Allow once is not available until the box has been scrolled to its end, and the window says why", async () => {
  const { page, question } = await shown({ page: { box: SCROLLS } }, LONG);
  assert.equal(page.focused, page.element("deny"));
  await tick(ALLOW_DELAY_MS);
  assert.equal(page.element("allow").disabled, true, "Allow once came with the box unread");
  assert.match(plain(page, "status"), /not available until the box above has been scrolled to its end/);
  await page.click("allow");
  assert.equal(question.done, false, "a click allowed with the box unread");
  await page.scroll("typed-box", END / 2);
  assert.equal(page.element("allow").disabled, true, "half of the box was taken for all of it");
  await page.scroll("typed-box", END - 2);
  assert.equal(page.element("allow").disabled, true, "a box 2 pixels short of its end was taken for read");
  await page.scroll("typed-box", END);
  assert.equal(page.element("allow").disabled, false);
  assert.equal(plain(page, "status"), "");
  assert.equal(page.focused, page.element("deny"), "the focus moved to Allow once");
  await page.click("allow");
  await question.promise;
  assert.equal(question.error, undefined);
  assert.ok(spend(question.token, question.resolution));
});

test("a box scrolled to its end before the second has passed still waits for the second, and stays read when scrolled back or when the window leaves the front and returns", async () => {
  const { page, question } = await shown({ page: { box: SCROLLS } }, LONG);
  await page.scroll("typed-box", END - 0.5);
  await tick(ALLOW_DELAY_MS - 1);
  assert.equal(page.element("allow").disabled, true, "the second was not waited for");
  await tick(1);
  assert.equal(page.element("allow").disabled, false);
  await page.scroll("typed-box", 0);
  assert.equal(page.element("allow").disabled, false, "scrolling back un-read the box");
  page.blur();
  assert.equal(page.element("allow").disabled, true);
  page.focus();
  await tick(ALLOW_DELAY_MS - 1);
  assert.equal(page.element("allow").disabled, true);
  await tick(1);
  assert.equal(page.element("allow").disabled, false);
  assert.equal(question.done, false);
});

test("a window made another size starts the reading again: a box that comes to scroll is unread, and one that no longer does is read", async () => {
  const { page } = await shown({}, LONG);
  await tick(ALLOW_DELAY_MS);
  assert.equal(page.element("allow").disabled, false, "a box that holds what it shows was unread");
  Object.assign(page.element("typed-box"), SCROLLS);
  page.fireWindow("resize");
  assert.equal(page.element("allow").disabled, true, "a box that came to scroll was read");
  assert.match(plain(page, "status"), /scrolled to its end/);
  await page.scroll("typed-box", END);
  assert.equal(page.element("allow").disabled, false);
  Object.assign(page.element("typed-box"), { scrollHeight: 400, scrollTop: 0 });
  page.fireWindow("resize");
  assert.equal(page.element("allow").disabled, true, "the reading was not started again");
  Object.assign(page.element("typed-box"), { scrollHeight: 288 });
  page.fireWindow("resize");
  assert.equal(page.element("allow").disabled, false, "a box that no longer scrolls stayed unread");
  assert.equal(plain(page, "status"), "");
});

test("a box that is not laid out is not read, a box that holds what it shows leaves Allow once as it was, and a call with no box ignores the box", async () => {
  const unlaid = await shown({ page: { box: { scrollHeight: 0, clientHeight: 0 } } }, LONG);
  await tick(5 * ALLOW_DELAY_MS);
  assert.equal(unlaid.page.element("allow").disabled, true, "a box with no size was taken for read");
  Object.assign(unlaid.page.element("typed-box"), { scrollHeight: 288, clientHeight: 288 });
  unlaid.page.fireWindow("resize");
  assert.equal(unlaid.page.element("allow").disabled, false);

  // A box 1 pixel taller than it shows is rounding and not more to read.
  const fits = await shown({ page: { box: { scrollHeight: 289, clientHeight: 288 } } }, LONG);
  await tick(ALLOW_DELAY_MS - 1);
  assert.equal(fits.page.element("allow").disabled, true);
  await tick(1);
  assert.equal(fits.page.element("allow").disabled, false);

  // The box of a call that carries nothing is hidden, and a hidden box has no size.
  for (const box of [{ scrollHeight: 0, clientHeight: 0 }, SCROLLS]) {
    const none = await shown({ page: { box } });
    assert.equal(none.page.element("typed-section").hidden, true);
    await tick(ALLOW_DELAY_MS);
    assert.equal(none.page.element("allow").disabled, false, "a hidden box held Allow once back");
    assert.equal(plain(none.page, "status"), "");
  }
});

test("a line feed in typed text is written out and does not break the line, and in code it does", async () => {
  const typed = await shown({}, { action: "type", text: "a\nb" });
  assert.deepEqual(text(typed.page, "typed"), ["a", { mark: "U+000A" }, "b"]);
  assert.equal(plain(typed.page, "typed-count"), "3 characters");
  assert.equal(typed.page.element("typed-section").className, "");
  const code = await shown({}, scriptOf("a\nb"));
  assert.deepEqual(text(code.page, "typed"), ["a", { mark: "U+000A" }, "\n", "b"]);
  assert.equal(plain(code.page, "typed-count"), "2 lines, 3 characters");
});

test("the page's words are cut to the limits and say how much was left out, and typed text is shown in full", async () => {
  const long = (limit) => "w".repeat(limit + 50);
  const { page } = await shown(
    {},
    {
      action: "type",
      text: "t".repeat(TYPED_TEXT_LIMIT),
      name: long(NAME_LIMIT),
      tag: long(NAME_LIMIT),
      excerpt: long(EXCERPT_LIMIT),
      goes: long(TARGET_LIMIT),
      url: long(URL_LIMIT),
    },
  );
  for (const [id, limit] of [
    ["name", NAME_LIMIT],
    ["tag", NAME_LIMIT],
    ["excerpt", EXCERPT_LIMIT],
    ["goes", TARGET_LIMIT],
    ["url", URL_LIMIT],
  ]) {
    assert.deepEqual(text(page, id), ["w".repeat(limit), { mark: "50 more characters not shown" }], id);
  }
  assert.deepEqual(text(page, "typed"), ["t".repeat(TYPED_TEXT_LIMIT)]);
  assert.equal(plain(page, "typed-count"), `${TYPED_TEXT_LIMIT} characters`);
  await tick(ALLOW_DELAY_MS);
  assert.equal(page.element("allow").disabled, false);
});

test("a description the window cannot show in full cannot be allowed", async () => {
  const bad = {
    "text too long to show": { action: "type", text: "t".repeat(TYPED_TEXT_LIMIT + 1) },
    "no text to type": { action: "type" },
    "an empty option": { action: "select", option: "" },
    "an action it does not know": { action: "scroll" },
    "a name that is not text": { name: 5 },
    "an address that is not text": { url: undefined },
    "a role that is not text": { role: 5 },
  };
  for (const [why, more] of Object.entries(bad)) {
    const { page, question } = await shown({}, more);
    await tick(5 * ALLOW_DELAY_MS);
    assert.equal(page.element("allow").disabled, true, why);
    await page.click("allow");
    assert.equal(question.done, false, `${why} was allowed`);
    assert.match(plain(page, "status"), /cannot be shown, so it cannot be allowed/, why);
    assert.equal(page.ports.page.sent.some((message) => message.type === "answer"), false, why);
    await tick(CONFIRMATION_WAIT_MS);
    assert.match(question.error?.message ?? "", /within 60 seconds/, why);
  }
  const none = await shown({}, { role: null });
  assert.deepEqual(text(none.page, "role"), [{ mark: "nothing" }]);
});

test("an element named by its number in a list is shown with that number and which of the elements of its role and name it is, and an element named otherwise shows neither", async () => {
  const plainly = await shown();
  assert.equal(plainly.page.element("number").hidden, true);
  assert.equal(plainly.page.element("number-term").hidden, true);

  const second = await shown({}, { number: 2, position: { index: 2, of: 3 } });
  assert.equal(second.page.element("number").hidden, false);
  assert.equal(second.page.element("number-term").hidden, false);
  assert.equal(plain(second.page, "number"), "2 in the last list, 2 of 3 with this role and name");
  // Two elements that look alike are told apart by the line.
  const first = await shown({}, { number: 1, position: { index: 1, of: 3 } });
  assert.equal(plain(first.page, "number"), "1 in the last list, 1 of 3 with this role and name");
  const unplaced = await shown({}, { number: 7 });
  assert.equal(plain(unplaced.page, "number"), "7 in the last list");
  // The element is still allowed once the person has waited.
  await tick(ALLOW_DELAY_MS);
  assert.equal(second.page.element("allow").disabled, false);
});

// ROUTE-10, BROWSER-29: a number a processor chose is marked distinctly from a
// number the person gave, so the person knows which kind of number they are
// allowing.
test("a number a processor chose says so in the window, distinct from a number the person gave", async () => {
  const chosen = await shown({}, { number: 7, chosen: true });
  assert.equal(plain(chosen.page, "number"), "7 in the last list, chosen by a processor");
  const placed = await shown({}, { number: 2, chosen: true, position: { index: 2, of: 3 } });
  assert.equal(
    plain(placed.page, "number"),
    "2 in the last list, chosen by a processor, 2 of 3 with this role and name",
  );
  const given = await shown({}, { number: 7 });
  assert.equal(plain(given.page, "number"), "7 in the last list");
  await tick(ALLOW_DELAY_MS);
  assert.equal(chosen.page.element("allow").disabled, false, "a chosen number cannot be allowed");
});

test("a mark that is not a plain yes that a processor chose the number cannot be shown, so it cannot be allowed", async () => {
  const bad = {
    "chosen that is not true": { number: 1, chosen: false },
    "chosen that is text": { number: 1, chosen: "yes" },
    "chosen with no number": { chosen: true },
  };
  for (const [why, more] of Object.entries(bad)) {
    const { page, question } = await shown({}, more);
    await tick(5 * ALLOW_DELAY_MS);
    assert.equal(page.element("allow").disabled, true, why);
    await page.click("allow");
    assert.equal(question.done, false, `${why} was allowed`);
    assert.match(plain(page, "status"), /cannot be shown, so it cannot be allowed/, why);
  }
});

test("a number or a place among elements that is not whole numbers cannot be shown, so it cannot be allowed", async () => {
  const bad = {
    "a number of zero": { number: 0 },
    "a negative number": { number: -1 },
    "a number with a fraction": { number: 1.5 },
    "a number that is text": { number: "2" },
    "a place with no number": { position: { index: 1, of: 2 } },
    "a place that is not a pair": { number: 1, position: "1 of 2" },
    "a place of zero": { number: 1, position: { index: 0, of: 2 } },
    "a place past the count": { number: 1, position: { index: 3, of: 2 } },
    "a count that is text": { number: 1, position: { index: 1, of: "2" } },
    "a place that is null": { number: 1, position: null },
  };
  for (const [why, more] of Object.entries(bad)) {
    const { page, question } = await shown({}, more);
    await tick(5 * ALLOW_DELAY_MS);
    assert.equal(page.element("allow").disabled, true, why);
    await page.click("allow");
    assert.equal(question.done, false, `${why} was allowed`);
    assert.match(plain(page, "status"), /cannot be shown, so it cannot be allowed/, why);
    await tick(CONFIRMATION_WAIT_MS);
  }
});

test("windows an earlier worker left open are closed as this one starts, and no other page of the extension", async () => {
  const fake = world();
  fake.contexts.push(
    { contextType: "TAB", documentUrl: ADDRESS, windowId: 55 },
    { contextType: "TAB", documentUrl: `chrome-extension://${EXTENSION}/options.html`, windowId: 56 },
    { contextType: "TAB", documentUrl: `${ADDRESS}?again`, windowId: 57 },
    { contextType: "TAB", documentUrl: ADDRESS, windowId: -1 },
    { contextType: "TAB", documentUrl: `${ADDRESS}x`, windowId: 58 },
  );
  await fake.confirmation.closeLeftovers();
  assert.deepEqual(fake.calls[0], ["runtime.getContexts", { contextTypes: ["TAB"] }]);
  assert.deepEqual(
    fake.calls.filter(([name]) => name === "windows.remove").map(([, id]) => id),
    [55, 57],
  );
  const failing = world();
  failing.chrome.runtime.getContexts = async () => {
    throw new Error("not a function");
  };
  await failing.confirmation.closeLeftovers();
});

const source = (name) => readFileSync(new URL(`../${name}`, import.meta.url), "utf8");

// What can turn a string into markup or code. The window's script never uses
// any of it: the page's words reach the window only as text.
const MARKUP = [
  [/\binnerHTML\b/, "innerHTML"],
  [/\bouterHTML\b/, "outerHTML"],
  [/insertAdjacentHTML/, "insertAdjacentHTML"],
  [/document\s*\.\s*write/, "document.write"],
  [/\beval\b/, "eval"],
  [/\bFunction\b/, "Function"],
  [/\bsetTimeout\s*\(\s*["'`]|\bsetInterval\s*\(\s*["'`]/, "a timer given a string"],
  [/createContextualFragment|DOMParser|\bsrcdoc\b|\bimportScripts\b/, "an HTML or code parser"],
  [/\bimport\s*\(/, "a dynamic import"],
];

const markupIn = (code) =>
  MARKUP.filter(([pattern]) => pattern.test(code)).map(([, name]) => name);

test("the window's scripts never turn a string into markup or code", () => {
  for (const name of [
    "actions.js",
    "approval.js",
    "confirm.js",
    "confirmation.js",
    "errors.js",
    "shown.js",
    "words.js",
  ]) {
    assert.deepEqual(markupIn(source(name)), [], name);
  }
  const bad = {
    innerHTML: "el.innerHTML = name;",
    outerHTML: "el.outerHTML = name;",
    insertAdjacentHTML: "el.insertAdjacentHTML('beforeend', name);",
    "document.write": "document.write(name);",
    eval: "eval(name);",
    Function: "new Function(name)();",
    "a timer given a string": "setTimeout('x()', 1);",
    "an HTML or code parser": "new DOMParser().parseFromString(name, 'text/html');",
    "a dynamic import": "import(name);",
  };
  for (const [name, code] of Object.entries(bad)) {
    assert.ok(markupIn(code).includes(name), `the scan misses ${name}`);
  }
});

test("the window's page loads nothing, runs nothing of its own and has no handler written in its markup", () => {
  const page = source("confirm.html");
  const csp = page.match(/http-equiv="Content-Security-Policy"\s+content="([^"]+)"/)?.[1];
  assert.equal(csp, "default-src 'none'; script-src 'self'; style-src 'self'");
  const scripts = [...page.matchAll(/<script\b([^>]*)>([\s\S]*?)<\/script>/g)];
  assert.equal(scripts.length, 1);
  assert.match(scripts[0][1], /\bsrc="confirm\.js"/);
  assert.equal(scripts[0][2].trim(), "", "an inline script");
  assert.deepEqual(page.match(/\son[a-z]+\s*=/gi) ?? [], [], "an event handler attribute");
  assert.deepEqual(page.match(/\sstyle\s*=/gi) ?? [], [], "an inline style");
  assert.deepEqual(page.match(/<style\b/gi) ?? [], [], "an inline style element");
  assert.deepEqual(
    page.match(/\b(?:src|href|action|data|poster|srcset)\s*=\s*"[^"]*"/gi).sort(),
    ['href="confirm.css"', 'src="confirm.js"'],
  );
  assert.deepEqual(page.match(/<(iframe|frame|object|embed|img|link|form|base|meta)\b/gi)?.sort(), [
    "<link",
    "<meta",
    "<meta",
  ]);
  assert.deepEqual(source("confirm.css").match(/url\s*\(|@import|@font-face/gi) ?? [], []);
});

// Brave 1.98.62 gives the window 568 pixels of height, and the page of the
// longest excerpt, typed text or name is 820 to 970 pixels tall, which would put the buttons at the
// end of the page out of view. The bar stays at the foot of the window and the rest of the
// page scrolls under it.
test("the wait line, the status and the buttons are one bar that stays at the foot of the window while the rest of the page scrolls", () => {
  const page = source("confirm.html");
  const opening = page.indexOf('<div class="bar">');
  assert.ok(opening > 0, "the page has no bar");
  // The bar is the div that opens there and the div that closes it, with the
  // div of the buttons inside.
  const divs = /<(\/?)div\b[^>]*>/g;
  divs.lastIndex = opening;
  let depth = 0;
  let closing = -1;
  for (let tag = divs.exec(page); tag !== null && closing < 0; tag = divs.exec(page)) {
    depth += tag[1] === "/" ? -1 : 1;
    closing = depth === 0 ? divs.lastIndex : -1;
  }
  assert.ok(closing > opening, "the bar is not closed");
  const before = page.slice(0, opening);
  const bar = page.slice(opening, closing);
  assert.equal(page.slice(closing, page.indexOf("<script")).trim(), "", "something follows the bar");
  for (const id of ["wait", "status", "deny", "allow"]) {
    assert.equal(before.includes(`id="${id}"`), false, `${id} is above the bar`);
    assert.equal(bar.includes(`id="${id}"`), true, `${id} is not in the bar`);
  }
  assert.deepEqual(bar.match(/<(?:h1|h2|dl|pre|section|label|input)\b/g) ?? [], [], "the bar holds the page's words");
  const rule = source("confirm.css").match(/(?:^|\n)\.bar\s*\{([^}]*)\}/)?.[1] ?? "";
  assert.match(rule, /position:\s*sticky/);
  assert.match(rule, /bottom:\s*0\s*;/);
  assert.match(rule, /background:\s*(?!transparent|none)\S+/, "text would show through the bar");
});

test("no web page can open, frame or send a message to the window or the worker", () => {
  const manifest = JSON.parse(source("manifest.json"));
  assert.equal(manifest.web_accessible_resources, undefined);
  assert.equal(manifest.externally_connectable, undefined);
  assert.equal(manifest.content_scripts, undefined);
  assert.ok(!JSON.stringify(manifest).includes("confirm"));
  assert.equal(CONFIRMATION_PORT, "bravebot-confirmation");
});

// ROUTE-9 and ROUTE-11 give the person's allow in the browser window as the only
// way to a token (BROWSER-33, BROWSER-34), and the window's allow is the only
// call of approve() that reaches confirmation.js:100. A second caller of
// approve(), anywhere outside this file, would let that code decide an action
// is allowed without the person ever seeing the element or document it acts on.
test("approve is called only by the window's own code, and spent only by the tools that act", () => {
  const CODE = scripts();
  assert.deepEqual(occurrences(CODE, "\\bapprove\\s*\\("), {
    "approval.js": 1,
    "confirmation.js": 1,
  });
  assert.deepEqual(occurrences(CODE, "\\bspend\\s*\\("), {
    "approval.js": 1,
    "tools.js": 2,
  });
  // The regex count above matches a call `approve(`, so it would miss a second
  // caller that reached the function under another name: an aliased import
  // (`import { approve as allow }`), a namespace import (`import * as A`, then
  // `const ok = A.approve; ok(r)`), a re-export or a dynamic import(). Every
  // script that can reach `approve` by any of these is pinned to
  // confirmation.js alone.
  assert.deepEqual(importersOf(CODE, "approve", "./approval.js"), ["confirmation.js"]);
});
