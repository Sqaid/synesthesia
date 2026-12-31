'use strict'
// The window. Everything that needs the PC is asked of the Rust side with `call`.

// ---- talking to Rust ----
const waiting = new Map()
let asked = 0
window.synesthesia = {
  answer(id, ok, data) { const w = waiting.get(id); waiting.delete(id); if (w) ok ? w.done(data) : w.fail(new Error(data)) },
  event(name, data) {
    if (name === 'progress') progress(data)
    if (name === 'heard') catching?.heard(data)
    if (name === 'link') gotLink(data)
    if (name === 'problem') note(data, true)
    if (name === 'update') { update = data; showUpdate() }
    if (name === 'packing') packing?.(data)
    if (name === 'updating') sayUpdate(`Downloading ${Math.round(data * 100)}%`)
  },
}
let lastUndo = null // undoes the last change, until something else changes
const CHANGES = ['edit', 'copy', 'put', 'take_off', 'delete', 'move', 'new_page', 'add', 'import', 'undo', 'unpack']
function call(cmd, args = {}) {
  if (CHANGES.includes(cmd)) lastUndo = null
  return new Promise((done, fail) => {
    waiting.set(++asked, { done, fail })
    window.ipc.postMessage(JSON.stringify({ id: asked, cmd, args }))
  })
}

// ---- small helpers ----
const $ = (id) => document.getElementById(id)
// Text is always set as text and never as HTML, because titles come from the internet.
function h(tag, props = {}, ...children) {
  const el = document.createElement(tag)
  for (const [k, v] of Object.entries(props)) {
    if (v === undefined || v === null || v === false) continue
    if (k.startsWith('on')) el.addEventListener(k.slice(2), v)
    else if (k in el && k !== 'list') el[k] = v
    else el.setAttribute(k, v === true ? '' : v)
  }
  el.append(...children.flat().filter((c) => c !== null && c !== undefined && c !== false))
  return el
}
// Line icons on a 24 by 24 grid. "f" at the start means filled.
const ICONS = {
  fry: 'M12 3.500c.500 3.500 5.500 5.500 5.500 10.500a5.500 5.500 0 0 1-11 0c0-2 1-3.500 2-4.500c.300 1.500 1 2.200 1.800 2.500C10 8.500 10.500 5.500 12 3.500z',
  nuke: 'M8 13.500a4.500 4.500 0 0 1-.500-8.500a5 5 0 0 1 9 0a4.500 4.500 0 0 1-.500 8.500zM10.500 13.500c0 3.200-.500 5.200-2.500 7M13.500 13.500c0 3.200.500 5.200 2.500 7M5.500 20.500h13',
  silence: 'M4 5v14M20 5v14M6.500 12h4M13.500 12h4M8.500 9.500l2.500 2.500-2.500 2.500M15.500 9.500l-2.500 2.500 2.500 2.500',
  pops: 'M3 12h4l1.500-3 2 5.500L13 4.500l2 12.500 1.500-5H21',
  low: 'M3.500 14.500h3.500v-6h4v9h4v-7h2.500v4h3',
  sounds: 'M12 12h.01M8.5 8a5.5 5.5 0 0 0 0 8M15.500 8a5.500 5.500 0 0 1 0 8M5.500 5a9.700 9.700 0 0 0 0 14M18.500 5a9.700 9.700 0 0 1 0 14',
  settings: 'M4 8h8M18 8h2M4 16h2M12 16h8M12.500 8a2.500 2.500 0 1 0 5 0a2.500 2.500 0 1 0-5 0M6.500 16a2.500 2.500 0 1 0 5 0a2.500 2.500 0 1 0-5 0',
  plus: 'M12 5v14M5 12h14', close: 'M6 6l12 12M18 6L6 18', search: 'M4.500 10.500a6 6 0 1 0 12 0a6 6 0 1 0-12 0M15 15l5 5',
  play: 'fM8.500 5.500v13l10.500-6.500z', stop: 'fM7 7h10v10H7z',
  folder: 'M3.500 18.500v-12h6l2 2.500h9v9.500z', trash: 'M5 7h14M9.500 7V4.500h5V7M7 7l.8 12.500h8.400L17 7M10.500 10.500v5.500M13.500 10.500v5.500',
  cut: 'M4 6a2.500 2.500 0 1 0 5 0a2.500 2.500 0 1 0-5 0M4 18a2.500 2.500 0 1 0 5 0a2.500 2.500 0 1 0-5 0M8.500 7.700L20 16.500M8.500 16.300L20 7.500',
  note: 'M9 17.500V6l10-2v11.500M4 17.500a2.500 2.500 0 1 0 5 0a2.500 2.500 0 1 0-5 0M14 15.500a2.500 2.500 0 1 0 5 0a2.500 2.500 0 1 0-5 0',
  keys: 'M4 4.500h4.500V9H4zM9.800 4.500h4.500V9H9.800zM15.600 4.500h4.500V9h-4.500zM4 15h4.500v4.500H4zM9.800 15h4.500v4.500H9.800zM15.600 15h4.500v4.500h-4.500z', info: 'M3.500 12a8.500 8.500 0 1 0 17 0a8.500 8.500 0 1 0-17 0M12 11v5M12 8h.01',
  speed: 'M4 17.500a8.500 8.500 0 1 1 16 0M12 16l4-6.500', pitch: 'M9 18.500a2.500 2.500 0 1 1-2.500-2.500H9V4.500M17 19.500v-15M13.500 8L17 4.500 20.500 8',
  fade: 'M3 19L10 6h4l7 13z', boost: 'M4 9.500v5h3.500L12 19V5L7.500 9.500zM15.500 12h6M18.500 9v6', undo: 'M8.500 5L4 9.500 8.500 14M4 9.500h10a5.500 5.500 0 0 1 0 11h-3',
  select: 'M4 12a8 8 0 1 0 16 0a8 8 0 1 0-16 0M8.500 12.200l2.500 2.500 4.500-5', check: 'M6 12.500l4 4 8-9',
  pack: 'M4 8l8-4 8 4v8.500l-8 4-8-4zM4 8l8 4 8-4M12 12v8.500', backup: 'M5 4.500h11l3.500 3.500v11.500H5zM8.500 4.500v4.500h6V4.500M8.500 19.500v-6h7.500v6', restore: 'M4.500 12a7.500 7.500 0 1 0 2.500-5.600M4.500 4.500v4.500H9M12 8v4.500l3 2',
  filter: 'M4 6.500h16M7 12h10M10 17.500h4',
  import: 'M12 15V4M7.500 8.500L12 4l4.500 4.500M5 13v6.500h14V13', copy: 'M8.500 8.500h11v11h-11zM15.500 8.500v-4h-11v11h4',
  bug: 'M8 13a4 5 0 1 0 8 0a4 5 0 1 0-8 0M9.500 8.300a2.500 2.500 0 0 1 5 0M12 10.500V18M8 12.500H4.500M19.500 12.500H16M8.700 16L6 18.500M15.300 16L18 18.500M8.900 9.800L6 7M15.100 9.800L18 7',
  link: 'M14 5h5v5M19 5l-8 8M16 14v5H5V8h5', update: 'M12 4v11M7.500 10.500L12 15l4.500-4.500M5 19.500h14', next: 'M5 12h14M13 6l6 6l-6 6', newpage: 'M13 4.500H6.500v15h11V9zM13 4.500V9h4.500M12 11.500v5M9.500 14h5', keyboard: 'M3.500 7h17v10.500h-17zM7 10.500h.01M10.500 10.500h.01M14 10.500h.01M17 10.500h.01M8.500 14h7', window: 'M4 5h16v14H4zM4 9.500h16',
}
function icon(name, size = 18) {
  const d = ICONS[name], solid = d[0] === 'f', ns = 'http://www.w3.org/2000/svg'
  const svg = document.createElementNS(ns, 'svg'), path = document.createElementNS(ns, 'path')
  const look = { width: size, height: size, viewBox: '0 0 24 24', 'aria-hidden': 'true', fill: solid ? 'currentColor' : 'none', stroke: solid ? 'none' : 'currentColor', 'stroke-width': 1.9, 'stroke-linecap': 'round', 'stroke-linejoin': 'round' }
  for (const [k, v] of Object.entries(look)) svg.setAttribute(k, v)
  path.setAttribute('d', solid ? d.slice(1) : d)
  svg.append(path)
  return svg
}
// The logo: five sound bars that form an eye.
const COLORS = ['#ffb347', '#ff6b4d', '#f0548c', '#9b6bf2', '#4ca4ff']
function mark(size) {
  const ns = 'http://www.w3.org/2000/svg', svg = document.createElementNS(ns, 'svg')
  const draw = (tag, look) => { const el = document.createElementNS(ns, tag); for (const [k, v] of Object.entries(look)) el.setAttribute(k, v); svg.append(el) }
  for (const [k, v] of Object.entries({ class: 'mark', width: size, height: size, viewBox: '60 60 392 392', 'aria-hidden': 'true', fill: 'none', 'stroke-width': 52, 'stroke-linecap': 'round' })) svg.setAttribute(k, v)
  for (const [i, d] of ['M96 240v32', 'M176 174v164', 'M256 130v252', 'M336 174v164', 'M416 240v32'].entries()) draw('path', { d, stroke: COLORS[i] })
  draw('circle', { cx: 256, cy: 256, r: 50, fill: 'var(--raised)' }); draw('circle', { cx: 256, cy: 256, r: 34, fill: '#f1eee8' })
  return svg
}
/** Every sound keeps one of the five colours. */
const colorOf = (s) => COLORS[[...s.id].reduce((a, c) => a + c.charCodeAt(0), 0) % 5]
const time = (s) => { s = Math.round(s); const m = Math.floor(s / 60), h = Math.floor(m / 60); return (h ? `${h}:${String(m % 60).padStart(2, '0')}` : m) + ':' + String(s % 60).padStart(2, '0') }
const fine = (s) => { const t = Math.round(s * 100), two = (n) => String(Math.floor(n)).padStart(2, '0'); return `${Math.floor(t / 6000)}:${two((t % 6000) / 100)}.${two(t % 100)}` }
const length = (s) => (s < 9.95 ? s.toFixed(1) + ' s' : time(s))
/** Reads 75, 1:15, 1:15.4 and 1:02:03. */
function seconds(text) {
  const parts = text.trim().replace(',', '.').split(':')
  if (parts.length > 3 || !parts.every((p) => /^\d+(\.\d+)?$/.test(p))) return null
  return parts.reduce((a, p) => a * 60 + +p, 0)
}
let noteTimer
function note(text, bad = false, undo = null) {
  lastUndo = undo ?? lastUndo
  $('note').replaceChildren(text, undo ? h('button', { className: 'undo', title: 'Ctrl+Z does this too', onclick: () => (lastUndo === undo ? undoLast() : ($('note').hidden = true)) }, icon('undo', 16), 'Undo') : '')
  $('note').className = bad ? 'note bad' : 'note'
  $('note').hidden = false
  // Shown again, so it is in front of a dialog that was opened in the meantime.
  if ($('note').matches(':popover-open')) $('note').hidePopover()
  $('note').showPopover()
  clearTimeout(noteTimer)
  noteTimer = setTimeout(() => ($('note').hidden = true), Math.max(undo ? 9000 : 3500, text.length * 70))
}
/** Runs something that may fail, and says so if it does. */
async function attempt(work) { try { return await work() } catch (e) { note(e.message, true) } }

function slider(value, label, change, done, { min = 0, max = 100, step = 1, text = (v) => v + '%' } = {}) {
  const shown = h('b')
  const input = h('input', { type: 'range', min, max, step, value, 'aria-label': label })
  const show = () => { shown.textContent = text(+input.value); input.setAttribute('aria-valuetext', shown.textContent); input.style.setProperty('--p', ((input.value - min) / (max - min)) * 100 + '%') }
  input.oninput = () => { show(); change?.(+input.value) }
  input.onchange = () => done?.(+input.value)
  show()
  return h('span', { className: 'slider' }, input, shown)
}
const PRESS = [[1, 'Start, press again to stop'], [2, 'Start over'], [0, 'Play on top of itself'], [3, 'Repeat until pressed again']]
const pressSelect = (value, change) => h('select', { 'aria-label': 'When you press the key', onchange: (e) => change?.(+e.target.value) }, PRESS.map(([v, name]) => h('option', { value: v, selected: v === value }, name)))

// ---- what the window knows ----
let config, sounds = [], outputs = [], usual = null, version = '', notRunning = '', setup = {}
let update = null, canUpdate = false // a newer version, and whether this copy knows where to look for one
let canContact = false // whether this copy knows the page of its developer
let boards = [] // the devices sounds can go to
let programs = [] // software that is on this PC, for the button at the top
let connected = false // whether there is a Stream Deck
let pages = [], plans = [], grows = [] // of all devices: what adding a sound, or asking for a page, will do on each page
let picked = null // a key the person clicked, as { page, key }
let trigger = null // the shortcut or pad for the next sound
let viewed = null // the page they are looking at, if it isn't the one the next sound goes to
let jobs = [] // downloads going on

async function loadState() { ({ config, sounds, outputs, usual, version, setup, update, can_update: canUpdate, can_contact: canContact, not_running: notRunning } = await call('state')) }
let looking = null
function loadDeck() {
  looking ??= (async () => {
    try { ({ boards, pages, plans, grows, programs, connected } = await call('look')) } catch (e) { note(e.message, true) }
    looking = null
    showDeck(); showGrid(); showLinkCard()
  })()
  return looking
}

// ---- Full or Lite ----
/** Lite only downloads and edits. app.rs leaves every device alone then, so nothing about them is shown. */
const lite = () => config?.lite === true
function showChecks() { $('thumbnail').checked = config.thumbnail; $('normalize').checked = config.normalize; $('format').replaceChildren(...formatOptions(config.format)) }
function showEdition() {
  document.body.classList.toggle('lite', lite())
  $('brand').lastChild.textContent = lite() ? 'Synesthesia Lite' : 'Synesthesia'
}
async function changeEdition(to) {
  config = await call('edition', { lite: to })
  picked = viewed = trigger = chooser = null
  showEdition(); await loadDeck()
  if (!$('settings').hidden) showSettings()
}

// ---- the devices ----
/** The device in use: the chosen one, or the first that was found. */
const board = () => boards.find((b) => b.id === config.device) ?? boards[0] ?? { id: '', name: 'Devices', kind: '', problem: 'Looking for your devices' }
const own = () => board().kind === 'own'
const app = () => board().kind === 'app' // a virtual soundboard
const here = () => pages.filter((p) => p.device === board().id)
const firstFree = (p) => { for (let r = 0; r < p.rows; r++) for (let c = 0; c < p.cols; c++) if (!p.keys.some((k) => k.col === c && k.row === r)) return [c, r]; return null }
const same = (a, b) => a && b && a[0] === b[0] && a[1] === b[1]
/** What adding a sound will do now. The same as `Plan` in deck.rs, { kind: 'full', why }, or nothing if the device isn't there. */
function planned(b = board()) {
  if (b.kind === 'own' || b.kind === 'app' || b.problem) return null
  if (picked && b === board()) return { kind: 'here', page: pages.findIndex((p) => p.id === picked.page), key: picked.key }
  return plans[pages.findIndex((p) => p.id === config.page?.page && p.device === b.id)] ?? b.plan
}
/** Where the next sound goes. A sound may only move if the person has read which one will. */
const goal = () => ({ device: board().problem ? '' : board().id, spot: picked, may_move: !!planned()?.moves, trigger: own() ? trigger : null })
const labelOf = (k) => `“${k.label.replace(/\s+/g, ' ')}”`
/** Says what will happen to the next sound, or to something else, when page `p` is in view. */
function explain(plan, p, what = 'the next sound') {
  const What = what[0].toUpperCase() + what.slice(1)
  if (plan.kind === 'full') return plan.why
  const full = firstFree(p) ? '' : 'This page is full. '
  if (plan.kind === 'here') {
    const to = pages[plan.page], n = keyNumber(to, plan.key)
    return to === p ? `${What} goes on key ${n}. Click another free key to use that one.` : `${full}${What} goes on ${pageName(to)}, key ${n}.`
  }
  const from = pages[plan.after], moving = from.keys.find((k) => k.id === plan.moves)
  if (moving) return `${pageName(from)} is full, so ${what} gets a new page. ${labelOf(moving)} moves there too, because its key becomes the arrow to the new page.`
  if (plan.arrow) return `${What} gets a new page. The last free key on ${pageName(from)} becomes the arrow to it.`
  return `${pageName(from)} is full, so ${what} gets a new page after it.`
}
const several = (list) => new Set(list).size > 1
function pageName(p) { return several(pages.filter((x) => x.device === p.device).map((x) => x.profile)) ? `${p.profile_name}, ${p.name}` : p.name }
const keyNumber = (p, [c, r]) => r * p.cols + c + 1
/** Where to put a sound to have it on the same key again. */
function goalOf(s) {
  for (const p of pages) { const k = p.keys.find((k) => k.id === s.key); if (k) return { device: p.device, spot: { page: p.id, key: [k.col, k.row] }, may_move: false, trigger: null } }
  return null
}
/** Where a sound's key is right now, even if it was moved in Stream Deck. */
function placeOf(s) {
  for (const p of pages) { const k = s.key && p.keys.find((k) => k.id === s.key && k.sound); if (k) return `${p.name}, key ${keyNumber(p, [k.col, k.row])}` }
  return null
}

function showDeck() {
  if (lite()) {
    $('where').textContent = 'It is saved in your sounds folder. You can trim and change it any time.'
    return
  }
  const b = board(), ok = !b.problem && !b.missing, spot = picked && here().find((x) => x.id === picked.page)
  if (picked && ok && (!spot || spot.keys.some((k) => same([k.col, k.row], picked.key)))) picked = null
  const plan = planned(), list = here()
  const p = list.find((x) => x.id === viewed) ?? pages[plan?.page ?? plan?.after] ?? list.find((x) => x.id === config.page?.page) ?? list[0]
  $('board').replaceChildren(...(boards.length ? boards : [b]).map((x) => h('option', { value: x.id, selected: x === b }, x.name)))
  $('state').className = ok ? 'state on' : 'state'
  $('state').lastChild.textContent = ok ? (own() ? 'Shortcuts and pads are ready' : `${b.name} ${app() ? 'is ready' : 'connected'}`) : b.problem ?? 'Choose your soundboard'
  showOpen()
  $('thumbnail').parentElement.hidden = b.kind !== 'streamdeck'
  $('page').hidden = !p || list.length < 2
  $('page').replaceChildren(...list.map((x) => h('option', { value: x.id, selected: x === p }, pageName(x))))
  $('newpage').hidden = !p || p.fixed
  $('newpage').onclick = () => newPage(p)
  $('keys').style.gridTemplateColumns = p ? `repeat(${p.cols}, minmax(0, 1fr))` : '1fr'
  if (own()) return showOwn(b)
  if (app()) return showApp(b)
  if (!p) {
    $('keys').replaceChildren(h('div', { className: 'nodeck' }, icon('keys', 28), ok ? 'No pages were found.' : b.problem))
    $('where').textContent = ok ? '' : 'You can already add sounds, and put them on a key later.'
    return
  }
  // Without a chosen key it is only kept, so it can be edited before it goes on one.
  $('where').textContent = picked ? explain(plan, p) : `It is saved in your sounds, so you can edit it first.${firstFree(p) ? ' To put it straight on a key, click a free one.' : ''}`
  const key = picked?.page === p.id ? picked.key : null
  const cells = []
  for (let r = 0; r < p.rows; r++) for (let c = 0; c < p.cols; c++) {
    const k = p.keys.find((k) => k.col === c && k.row === r)
    const style = `--c:${COLORS[p.cols > 1 ? Math.round((c * 4) / (p.cols - 1)) : 2]}`
    const spot = { 'data-page': p.id, 'data-at': `${c},${r}` }
    if (k) {
      // A sound can be opened and moved, whoever made it. The key for the YouTube link can only be moved.
      const moves = k.sound || k.id === config.link_deck, name = k.label.replace(/\s+/g, ' ')
      cells.push(h(k.sound ? 'button' : 'div', { ...spot, 'data-sound': k.sound, className: `key${k.sound ? ' sound' : ''}${moves ? ' moves' : ''}`, style,
        title: k.sound ? `${name}\nClick to edit it, or drag it to another key` : moves ? `${name}\nDrag it to another key` : k.label,
        onclick: k.sound && (() => openKey(k)), onpointerdown: moves && ((e) => grab(e, { key: k, page: p, name })) }, h('span', {}, k.label)))
    } else {
      const on = same([c, r], key)
      cells.push(h('button', { ...spot, 'data-free': true, type: 'button', className: 'key', style, 'aria-pressed': String(!!on), 'aria-label': `Key ${keyNumber(p, [c, r])}, free`, title: on ? 'The next sound goes here. Click again to not use it' : 'Click to put the next sound here', onclick: () => { picked = on ? null : { page: p.id, key: [c, r] }; viewed = p.id; showDeck() } }, on ? 'Next' : 'Free'))
    }
  }
  $('keys').replaceChildren(...cells)
}

/** Makes a page right away, without a sound. */
function newPage(p) {
  const plan = grows[pages.indexOf(p)]
  if (plan.kind === 'full') return note(plan.why, true)
  const work = () => attempt(async () => {
    $('newpage').disabled = true
    try {
      const r = await call('new_page', { id: p.id, may_move: !!plan.moves })
      picked = viewed = null
      config = await call('config', { page: { page: r.page } })
      if (r.moved) await loadState() // the sound that moved has a new key
      await loadDeck()
      const now = pages.find((x) => x.id === r.page)
      note(`${now ? pageName(now) : 'The new page'} is ready.${r.warning ? ' ' + r.warning : ''}`, !!r.warning)
    } finally { $('newpage').disabled = false }
  })
  const moving = p.keys.find((k) => k.id === plan.moves)
  if (!moving) return work()
  const box = $('ask')
  const go = h('button', { className: 'main', onclick: async () => { go.disabled = true; await work(); box.close() } }, icon('newpage'), 'Make the page')
  box.replaceChildren(h('h2', {}, 'Make a new page?'),
    h('p', { className: 'soft' }, `${pageName(p)} is full. ${labelOf(moving)} moves to the new page, because its key becomes the arrow to it.`),
    h('div', {}, h('button', { onclick: () => box.close() }, 'Cancel'), go))
  box.showModal()
}

$('board').onchange = (e) => attempt(async () => { picked = viewed = null; config = await call('config', { device: e.target.value }); showDeck() })
$('page').onchange = (e) => attempt(async () => { picked = null; viewed = e.target.value; config = await call('config', { page: { page: e.target.value } }); showDeck() })
/** What the button at the top can open. The Stream Deck app only counts when there is a Stream Deck. */
const openable = () => [...(connected ? [{ id: 'streamdeck', name: 'Stream Deck' }] : []), ...programs]
/** The chosen program, or else the one that fits best. */
const opens = () => openable().find((p) => p.id === config.software) ?? bestFit()
function bestFit() {
  if (connected) return openable()[0]
  const b = board(), first = b.kind === 'goxlr' ? 'GoXLR Utility' : b.name
  return programs.find((p) => p.id === first) ?? programs.find((p) => p.id !== 'other') ?? null
}
function showOpen() {
  const p = opens()
  $('open').hidden = !boards.length
  $('open').replaceChildren(icon(p?.id === 'streamdeck' ? 'keys' : 'window'), p ? `Open ${p.name}` : 'Choose software')
  $('open').title = p ? '' : 'Choose the program that this button opens'
}
async function pickProgram(soundboard = false) {
  const c = await call('pick_program', { soundboard })
  if (c) { config = c; await loadDeck() }
}
$('open').onclick = () => attempt(async () => {
  const p = opens()
  if (!p) return pickProgram()
  if (p.id !== 'streamdeck') return call('open_program', { id: p.id })
  $('open').disabled = true
  try {
    await call('open_deck')
    // If it wasn't running, it takes a while before it answers.
    for (let i = 0; i < 20 && boards.some((b) => b.problem === notRunning); i++) { await new Promise((r) => setTimeout(r, 1000)); await loadDeck() }
  } finally { $('open').disabled = false }
})
$('thumbnail').onchange = (e) => attempt(async () => { config = await call('config', { thumbnail: e.target.checked }) }).then(() => (e.target.checked = config.thumbnail))

/** The formats every device can play. WAV starts without a delay, and MP3 is small and works everywhere. */
const FORMATS = [['Recommended', ['wav', 'mp3']], ['Other formats', ['flac', 'm4a']]]
const formatOptions = (now) => FORMATS.map(([label, all]) => h('optgroup', { label }, all.map((f) => h('option', { value: f, selected: f === now }, f.toUpperCase()))))
const formatOf = (s) => { const f = s.file.split('.').pop().toLowerCase(); return FORMATS.some(([, all]) => all.includes(f)) ? f : 'wav' }
$('format').onchange = (e) => attempt(async () => { config = await call('config', { format: e.target.value }) }).then(() => (e.target.value = config.format))
$('normalize').onchange = (e) => attempt(async () => { config = await call('config', { normalize: e.target.checked }) }).then(() => (e.target.checked = config.normalize))

// ---- shortcuts and pads ----
let catching = null // the button that waits for a shortcut or pad
/** A button that takes a shortcut or pad. `id` is the sound it is for, if there is one yet. */
function catcher(value, id, change) {
  const button = h('button', { type: 'button', className: 'catch' })
  const clear = h('button', { type: 'button', className: 'plain square', 'aria-label': 'Remove the shortcut', title: 'Remove', onclick: () => attempt(async () => { await change(null); value = null; show() }) }, icon('close', 16))
  const me = {
    async stop() { if (catching === me) { catching = null; show(); await attempt(() => call('listen', { on: false })) } },
    async heard(t) {
      await me.stop()
      await attempt(async () => { await call('usable', { id, trigger: t }); await change(t); value = t; show() })
    },
  }
  function show() {
    const on = catching === me
    button.classList.toggle('on', on)
    button.replaceChildren(icon('keyboard'), on ? 'Press a shortcut or pad now. Esc stops.' : value?.label ?? 'Choose a shortcut or pad')
    clear.hidden = on || !value
  }
  button.onclick = async () => {
    if (catching === me) return me.stop()
    await catching?.stop()
    catching = me; show()
    await attempt(() => call('listen', { on: true }))
  }
  show()
  return h('span', { className: 'catcher' }, button, clear)
}
const NAMES = { ' ': 'Space', ArrowUp: 'Up', ArrowDown: 'Down', ArrowLeft: 'Left', ArrowRight: 'Right' }
addEventListener('keydown', (e) => {
  if (!catching) return
  e.preventDefault(); e.stopImmediatePropagation()
  if (e.key === 'Escape') return catching.stop()
  if (e.repeat || ['Control', 'Alt', 'AltGraph', 'Shift', 'Meta'].includes(e.key)) return
  const held = [[2, e.ctrlKey, 'Ctrl'], [1, e.altKey, 'Alt'], [4, e.shiftKey, 'Shift'], [8, e.metaKey, 'Win']].filter((m) => m[1])
  const key = /^(Key|Digit)/.test(e.code) ? String.fromCharCode(e.keyCode) : e.code.startsWith('Numpad') ? 'Num ' + e.code.slice(6) : NAMES[e.key] ?? (e.key.length === 1 ? e.key.toUpperCase() : e.key)
  // Windows and the browser number their keys in the same way.
  catching.heard({ kind: 'keys', mods: held.reduce((a, m) => a + m[0], 0), code: e.keyCode, label: [...held.map((m) => m[2]), key].join('+') })
}, true)
addEventListener('blur', () => catching?.stop())

let chooser = null // stays the same while the rest is drawn again
function showOwn(b) {
  chooser ??= catcher(trigger, '', (t) => { trigger = t; showDeck() })
  const midi = b.midi.length ? `MIDI plugged in: ${b.midi.join(', ')}.` : 'No MIDI device is plugged in.'
  $('keys').replaceChildren(h('div', { className: 'own' }, chooser,
    h('p', { className: 'soft' }, `Works with any keyboard, macro pad or mouse that can send a shortcut, and with MIDI pads. ${midi}`),
    h('p', { className: 'soft' }, config.background ? 'Synesthesia plays these sounds itself. When you close the window, it stays next to the clock so they keep working.' : 'Synesthesia plays these sounds itself, so they only work while its window is open. You can change that in Settings.')))
  $('where').textContent = trigger ? `The next sound plays when you press ${trigger.label}.` : 'Choose a shortcut or pad for the next sound, or add it now and choose one later.'
}

/** Virtual soundboards. Only some let another program add a sound. For the rest it is copied, ready to paste. */
function showApp(b) {
  const other = b.id === 'app|other'
  const choose = other && h('button', { type: 'button', onclick: () => attempt(() => pickProgram(true)) }, icon('folder', 16), b.missing ? 'Choose its program' : 'Choose another program')
  const steps = ['Download a sound, then click it to edit it.', `Press Add to ${b.missing ? 'your soundboard' : b.name}. It opens, and the sound is copied.`, 'Add a sound there. In the window where you choose a file, press Ctrl+V and then Enter.']
  $('keys').replaceChildren(h('div', { className: 'own' }, ...(b.direct
    ? [h('p', {}, `Click one of your sounds and press Add to ${b.name}. It shows up there by itself.`), h('p', { className: 'soft' }, `This needs the full version of ${b.name}. The trial doesn’t take sounds from other programs.`)]
    : [h('ol', {}, steps.map((s) => h('li', {}, s))), h('p', { className: 'soft' }, 'If you trim a sound later, add it there again.')]), choose))
  $('where').textContent = `It is saved in your sounds, so you can edit it first.${b.missing ? '' : ` Click it there to add it to ${b.name}.`}`
}

// ---- adding ----
async function add() {
  const link = $('link').value.trim()
  if (!link) { note('Paste a YouTube link first.'); return $('link').focus() }
  const job = { id: crypto.randomUUID(), title: '', step: 'find', part: 0 }
  // It only goes somewhere right away if a key or shortcut was chosen for it.
  const to = picked || (own() && trigger) ? goal() : null, name = board().name
  $('link').value = ''; picked = viewed = trigger = chooser = null
  jobs.unshift(job); showGrid(); showDeck()
  try {
    const r = await call('add', { job: job.id, link, goal: to })
    jobs = jobs.filter((j) => j !== job); sounds.unshift(r.sound)
    if (r.moved) await loadState() // the sound that moved has a new key
    reveal(r.sound)
    if (r.trim && !document.querySelector('dialog[open]')) { picked ??= to?.spot ?? null; edit(r.sound, to?.trigger); note('This video is long, so choose the part you want.') }
    else if (r.problem) note(`“${r.sound.name}” is saved, but not on a key yet. ${r.problem}`, true)
    await loadDeck()
    if (r.trim || r.problem) return
    if (to || lite()) placed(r, name)
    else note(`“${r.sound.name}” is in your sounds. Click it to edit it${canDrag() ? ', or drag it onto a key' : ''}.`)
  } catch (e) {
    jobs = jobs.filter((j) => j !== job); showGrid()
    if (e.message !== 'Cancelled') { note(e.message, true); if (!$('link').value) $('link').value = link }
  }
}
// ---- files from this PC ----
const KINDS = /\.(mp3|wav|flac|m4a|aac|oga|ogg|mp4|m4v|m4b|mov)$/i
/** Hands a dropped file over in pieces, because a page never gets to know where a file is. */
async function send(file) {
  const id = `${crypto.randomUUID()}.${file.name.split('.').pop().toLowerCase()}`, piece = 8e6
  for (let at = 0; at < file.size; at += piece) {
    const r = await fetch(`/upload/${id}`, { method: 'POST', body: await file.slice(at, at + piece).arrayBuffer() })
    if (!r.ok) throw new Error('The file can’t be read. Your disk may be full.')
  }
  return id
}
/** Adds files, given as { name, path } or { name, file }. The first one can go straight to a key. */
async function takeIn(files, spot = null) {
  const packs = files.filter((f) => /\.zip$/i.test(f.name)), pack = packs[0]
  if (pack) {
    if (files.length > 1) return note('Open a pack or a backup on its own, without other files.')
    view('sounds')
    return openPack(pack.path ? { path: pack.path } : { upload: await send(pack.file) })
  }
  const good = files.filter((f) => KINDS.test(f.name)), problems = []
  if (!good.length) return note('Synesthesia opens MP3, WAV, FLAC, M4A, AAC, OGG and MP4 files, and its own sound packs.', true)
  if (good.length < files.length) problems.push('Some files aren’t sounds, so they were left out.')
  const waiting = good.map((f) => ({ id: crypto.randomUUID(), title: f.name, step: 'read', part: 0, stays: true }))
  jobs.unshift(...waiting); view('sounds'); showGrid()
  let last = null, count = 0
  for (const [i, f] of good.entries()) {
    try {
      const goal = spot && !i ? { device: board().id, spot, may_move: false, trigger: null } : null
      const r = await call('import', { ...(f.path ? { path: f.path } : { upload: await send(f.file) }), name: f.name, goal })
      sounds.unshift(r.sound); last = { ...r, goal }; count++
      if (r.problem) problems.push(r.problem)
    } catch (e) { problems.push(e.message) }
    jobs = jobs.filter((x) => x !== waiting[i]); showGrid()
  }
  if (last) reveal(last.sound)
  if (last?.goal) await loadDeck()
  if (last?.goal && last.trim) picked = spot // it goes there once a part is chosen
  if (problems.length) note(problems.join(' '), true)
  else if (last?.goal && !last.trim && count === 1) placed(last, board().name)
  else if (count > 1) note(`${count} sounds are added.${canDrag() ? ' Drag one onto a key to put it there.' : ''}`)
  // A single one is opened right away, unless it is on its key already.
  if (count === 1 && (!last.goal || last.trim) && !document.querySelector('dialog[open]')) edit(last.sound)
}
$('import').onclick = () => attempt(async () => {
  const paths = await call('pick_sounds')
  if (paths.length) await takeIn(paths.map((path) => ({ name: path.split('\\').pop(), path })))
})

// ---- dragging ----
/** What is being dragged: a key as { key, page }, or a sound of the library as { sound }. */
let drag = null
let dropped = 0 // when it was let go, because that isn’t a click too
const canDrag = () => !lite() && !own() && !app() && !board().problem && here().length > 0
function grab(e, what) {
  if (e.button || drag || !canDrag() || document.querySelector('dialog[open]')) return
  drag = { ...what, pointer: e.pointerId, from: [e.clientX, e.clientY], x: e.clientX, y: e.clientY, ghost: null, over: null, page_since: 0 }
}
function letGo() {
  if (!drag) return
  drag.ghost?.remove(); drag.over?.classList.remove('over')
  document.body.classList.remove('dragging')
  drag = null
}
/** Whether this can be dropped on a key. A key swaps with another sound on its page, and nothing else is ever replaced. */
function takes(cell) {
  if (!cell) return false
  if (cell.dataset.free !== undefined) return true
  return !!drag.key && cell.dataset.sound !== undefined && cell.dataset.page === drag.page.id && !drag.page.fixed && cell.dataset.at !== `${drag.key.col},${drag.key.row}`
}
/** Finds the key that is under it now. */
function aim() {
  drag.ghost.style.transform = `translate(${Math.min(drag.x + 14, innerWidth - drag.ghost.offsetWidth - 8)}px, ${drag.y + 12}px)`
  const under = document.elementFromPoint(drag.x, drag.y), cell = under?.closest('[data-at]') ?? null
  const over = takes(cell) ? cell : null
  if (over !== drag.over) { drag.over?.classList.remove('over'); over?.classList.add('over'); drag.over = over }
  return under
}
function carry(now) {
  if (!drag?.ghost) return
  const under = aim()
  // Held over the list of pages, it goes on to the next page.
  if (under?.closest('#page')) {
    drag.page_since ||= now
    if (now - drag.page_since > 650) {
      const all = [...$('page').options].map((o) => o.value)
      viewed = all[(all.indexOf($('page').value) + 1) % all.length]; drag.page_since = now; showDeck()
    }
  } else drag.page_since = 0
  // The keys can be out of view when a sound comes from further down.
  const list = $('sounds'), box = list.getBoundingClientRect()
  if (drag.y < box.top + 60) list.scrollTop -= 14
  else if (drag.y > box.bottom - 40) list.scrollTop += 14
  requestAnimationFrame(carry)
}
addEventListener('pointermove', (e) => {
  if (e.pointerId !== drag?.pointer) return
  drag.x = e.clientX; drag.y = e.clientY
  if (drag.ghost || Math.hypot(drag.x - drag.from[0], drag.y - drag.from[1]) < 6) return
  drag.ghost = h('div', { className: 'ghost' }, icon('note', 16), drag.name)
  document.body.append(drag.ghost); document.body.classList.add('dragging')
  document.body.setPointerCapture(e.pointerId) // the key itself may be drawn again meanwhile
  requestAnimationFrame(carry)
})
addEventListener('pointerup', (e) => {
  if (e.pointerId !== drag?.pointer) return
  if (drag.ghost) { drag.x = e.clientX; drag.y = e.clientY; aim() }
  const { ghost, over, key, sound, page } = drag
  letGo()
  if (!ghost) return
  dropped = performance.now()
  if (!over) return
  const spot = { page: over.dataset.page, key: over.dataset.at.split(',').map(Number) }
  busyKeys(() => (key ? moveKey(key, spot, { page: page.id, key: [key.col, key.row] }) : dropSound(sound, spot)))
})
addEventListener('pointercancel', letGo)
addEventListener('keydown', (e) => { if (e.key === 'Escape' && drag) letGo() })
addEventListener('click', (e) => { if (performance.now() - dropped < 250) { e.preventDefault(); e.stopImmediatePropagation() } }, true)
document.addEventListener('dragstart', (e) => { if (!e.target.matches?.('input')) e.preventDefault() })

let changing = false
/** One change at a time, because the keys look different after it. */
async function busyKeys(work) {
  if (changing) return
  changing = true; $('keys').classList.add('busy')
  try { await attempt(work) } finally { changing = false; $('keys').classList.remove('busy') }
}
const nameOfSpot = (spot) => { const p = pages.find((x) => x.id === spot.page); return p ? `${pageName(p)}, key ${keyNumber(p, spot.key)}` : 'its new key' }
async function moveKey(key, spot, from) {
  await call('move', { id: key.id, spot })
  picked = null
  await loadState(); await loadDeck()
  // On another page it is a new key.
  const now = pages.find((p) => p.id === spot.page)?.keys.find((k) => same([k.col, k.row], spot.key))
  note(`${labelOf(key)} is on ${nameOfSpot(spot)} now.`, false, now && (() => call('move', { id: now.id, spot: from })))
}
/** Undoes the last change to a key or a sound. */
function undoLast() {
  const work = lastUndo
  if (!work || document.querySelector('dialog[open]')) return
  lastUndo = null; stopSound()
  busyKeys(async () => { await work(); picked = null; await loadState(); await loadDeck(); note('Undone.') })
}
addEventListener('keydown', (e) => { if ((e.ctrlKey || e.metaKey) && !e.shiftKey && !e.altKey && e.key.toLowerCase() === 'z' && !e.target.matches?.('input[type=text]') && lastUndo) { e.preventDefault(); undoLast() } })
/** A sound that is on a key already gets a copy for the other key, so each can be edited on its own. */
async function dropSound(s, spot) {
  const again = placeOf(s)
  if (again) s = await call('copy', { ...fieldsOf(s), ...copyName(s, s), stays: false })
  try {
    const r = await call('put', { id: s.id, goal: { device: board().id, spot, may_move: false, trigger: null } })
    if (again) sounds.unshift(r.sound); else swap(r.sound)
    picked = null
    await loadDeck()
    const back = () => call(again ? 'delete' : 'take_off', { id: s.id })
    note(again ? `“${s.name}” is on ${nameOfSpot(spot)}. You can edit each key on its own.` : `“${s.name}” is on ${nameOfSpot(spot)}.${r.warning ? ' ' + r.warning : ''}`, false, back)
  } catch (e) { if (again) await call('discard', { id: s.id }); throw e }
}
/** Opens the sound of a key. One that was made in the Stream Deck app is only kept if it is saved. */
function openKey(k) {
  const s = sounds.find((x) => x.key === k.id)
  if (s) return edit(s)
  busyKeys(async () => {
    const found = await call('adopt', { id: k.id })
    if (document.querySelector('dialog[open]')) return call('discard', { id: found.id })
    sounds.unshift(found)
    edit(found, null, true)
  })
}

function placed({ sound, warning }, name, paste, undo = null) {
  if (lite()) return note(`“${sound.name}” is saved in your sounds folder.`)
  if (paste) return note(`“${sound.name}” is copied. In ${name}, add a sound, then press Ctrl+V and Enter.`)
  if (sound.given === name) return note(`“${sound.name}” is in ${name}.`)
  const at = placeOf(sound), says = at ? `is on ${name}: ${at}` : sound.trigger ? `plays when you press ${sound.trigger.label}` : 'is in your sounds'
  note(`“${sound.name}” ${says}.${warning ? ' ' + warning : ''}`, !!warning, undo)
}
function progress(p) {
  const job = jobs.find((j) => j.id === p.job)
  if (!job) return
  Object.assign(job, { title: p.title, step: p.step, part: p.part })
  const cell = document.querySelector(`[data-job="${job.id}"]`)
  if (cell) fillJob(cell, job)
}
const STEPS = { read: 'Reading the file', find: 'Looking up the video', download: 'Downloading', save: 'Saving' }
function fillJob(cell, job) {
  cell.querySelector('.name').textContent = job.title || 'YouTube link'
  cell.querySelector('.soft').textContent = STEPS[job.step] + (job.step === 'download' ? `, ${Math.round(job.part * 100)}%` : '')
  cell.querySelector('.bar i').style.width = job.part * 100 + '%'
}
$('add').onsubmit = (e) => { e.preventDefault(); add() }

// A link can also be pasted anywhere, or dragged in from the browser.
document.addEventListener('paste', (e) => {
  if (e.target.matches('input') || document.querySelector('dialog[open]')) return
  $('link').value = e.clipboardData.getData('text').trim(); view('sounds'); $('link').focus()
})
let hovered = null // the key under a file
function hover(cell, files) {
  if (cell !== hovered) { hovered?.classList.remove('over'); cell?.classList.add('over'); hovered = cell }
  $('drop').hidden = !files
  document.body.classList.toggle('filing', files)
}
const keyUnder = (e) => (canDrag() && e.target.closest?.('[data-free]')) || null
document.addEventListener('dragover', (e) => {
  e.preventDefault()
  if (!e.dataTransfer.types.includes('Files') || document.querySelector('dialog[open]')) return
  $('drop').textContent = canDrag() ? 'Drop it on a free key, or anywhere else to edit it first' : 'Drop it here to add it'
  hover(keyUnder(e), true)
})
document.addEventListener('dragleave', (e) => { if (!e.relatedTarget) hover(null, false) })
document.addEventListener('drop', (e) => {
  e.preventDefault()
  const cell = keyUnder(e), files = [...e.dataTransfer.files]
  hover(null, false)
  if (files.length && !e.dataTransfer.types.includes('text/uri-list')) {
    if (document.querySelector('dialog[open]')) return note('Close this first, then drop the file again.')
    const spot = cell && { page: cell.dataset.page, key: cell.dataset.at.split(',').map(Number) }
    return void attempt(() => takeIn(files.map((file) => ({ name: file.name, file })), spot))
  }
  const text = (e.dataTransfer.getData('text/uri-list') || e.dataTransfer.getData('text')).split('\n')[0].trim()
  if (text && !document.querySelector('dialog[open]')) { $('link').value = text; view('sounds'); $('link').focus() }
})

// ---- listening ----
const audio = new Audio()
let playing = null // { id, start, end, tick, over, made }
function stopSound() { audio.pause(); const p = playing; playing = null; document.body.classList.remove('playing'); p?.over() }
// The original is played, so evening out its loudness has to be done here as well.
let boost = null
function setGain(gain) {
  if (!boost) {
    if (gain === 1) return
    const all = new AudioContext()
    boost = all.createGain()
    all.createMediaElementSource(audio).connect(boost).connect(all.destination)
  }
  boost.context.resume()
  boost.gain.value = gain
}
// Psst. These are secret. Every easter egg asks this first, so the one switch in Settings is for all of them.
const eggs = () => config.easter_eggs
const face = new Image()
face.src = '/boom.png'
const booms = new Map() // for every sound, when it booms
function findBooms(s) {
  if (!eggs()) return Promise.resolve([])
  if (!booms.has(s.id)) booms.set(s.id, call('booms', { id: s.id }).catch(() => []))
  return booms.get(s.id)
}
function boom() {
  if (!eggs()) return // switched off while a sound was playing
  const box = $('booms'), one = face.cloneNode()
  if (!box.children.length) box.showPopover() // in front of everything, also of the editor
  box.append(one)
  if (!matchMedia('(prefers-reduced-motion: reduce)').matches) one.animate([{ transform: 'scale(0.85)' }, { transform: 'scale(1.04)', offset: 0.6 }, { transform: 'none' }], { duration: 160, easing: 'ease-out' })
  // Each one starts half see-through, so the more there are, the clearer it gets.
  one.animate([{ opacity: 0.5 }, { opacity: 0 }], { duration: 3500, easing: 'ease-in' }).onfinish = () => { one.remove(); if (!box.children.length) box.hidePopover() }
}
// Effects can’t be done here, so then the file that Synesthesia made is played. It begins at `start`.
const EFFECTS = ['fry', 'nuke', 'low', 'pops']
/** The effects with a number, and the number that changes nothing. */
const PLAIN = { speed: 1, pitch: 0, fade_in: 0, fade_out: 0, boost: 0 }
const mixOf = (s) => Object.fromEntries(Object.keys(PLAIN).map((k) => [k, s[k]]))
const hasEffects = (s) => EFFECTS.some((e) => s[e]) || Object.keys(PLAIN).some((k) => s[k] !== PLAIN[k])
/** What was done to a sound, in a few words. */
const doneTo = (s) => [s.fry && 'fried', s.nuke && 'nuked', s.low && 'low quality', s.speed < 1 && 'slowed', s.speed > 1 && 'sped up', s.pitch > 0 && 'high', s.pitch < 0 && 'deep', s.boost > 0 && 'loud'].filter(Boolean)
/** A name that tells a sound apart from `others`, like “Air horn (fried)” or “Air horn 2”. */
function nameFor(base, s, others) {
  const taken = new Set(others.map((x) => x.name.toLowerCase())), done = doneTo(s).slice(0, 2)
  for (let n = 1; ; n++) {
    const more = (done.length ? ` (${done.join(', ')})` : '') + (n > 1 ? ` ${n}` : ''), short = base.slice(0, 60 - more.length).trim()
    if (!taken.has((short + more).toLowerCase())) return { name: short + more, base: short }
  }
}
/** The name for a copy of `s` with the effects of `as`. */
const copyName = (s, as) => nameFor(s.base ?? s.name, as, sounds)
const madeUrl = (s) => (hasEffects(s) ? `/media/${s.id}.made?${[formatOf(s), s.start, s.end, s.normalize, ...EFFECTS.map((e) => s[e]), s.amount, s.fry_amount, ...Object.values(mixOf(s))].join('-')}` : null)
function playSound(s, { from = s.start, start = s.start, end = s.end, volume = s.volume, gain = s.gain, made = madeUrl(s), speed = s.speed, tick = () => {}, over = () => {} } = {}) {
  stopSound()
  const me = (playing = { id: s.id, start, end, tick, over, made })
  const url = made ?? `/media/${s.id}.original`, begin = made ? start : 0, pace = made ? speed : 1 // times are those of the original
  if (!audio.src.endsWith(url)) audio.src = url
  audio.volume = volume / 100
  setGain(gain)
  audio.currentTime = (from - begin) / pace
  document.body.classList.add('playing')
  audio.play().catch((e) => { if (playing === me) { stopSound(); if (e.name !== 'AbortError') note('This sound can’t be played. Its original file may be missing.', true) } })
  let times = null, seen = from - 0.1, was = from
  findBooms(s).then((t) => (times = t))
  const step = () => {
    if (playing !== me) return
    const now = begin + audio.currentTime * pace
    if (now < was || now - was > 0.5) seen = now - 0.1 // it skipped to somewhere else
    was = now
    if (times) { for (const t of times) if (t > seen && t <= now && now - t < 1.5) boom(); seen = Math.max(seen, now) }
    if (audio.ended || now >= me.end) return stopSound()
    me.tick(now)
    requestAnimationFrame(step)
  }
  requestAnimationFrame(step)
}

// ---- the order and the filters ----
const KB = 1024, MB = KB * KB
const sizeOf = (n) => (n < MB ? `${Math.max(1, Math.round(n / KB))} KB` : `${(n / MB).toFixed(1)} MB`)
const lasts = (s) => (s.end - s.start) / s.speed
/** Whether it was added today, or on one of the days before it. */
const within = (days) => (s) => { const d = new Date(); d.setHours(0, 0, 0, 0); d.setDate(d.getDate() - days + 1); return s.created >= d / 1000 }
const ORDERS = {
  new: ['Newest first'], old: ['Oldest first'], name: ['Name', (a, b) => a.name.localeCompare(b.name, undefined, { numeric: true })],
  short: ['Shortest first', (a, b) => lasts(a) - lasts(b)], long: ['Longest first', (a, b) => lasts(b) - lasts(a)],
  small: ['Smallest file first', (a, b) => a.bytes - b.bytes], big: ['Biggest file first', (a, b) => b.bytes - a.bytes],
}
/** Every filter with its choices. The first choice of each is everything. */
const FILTERS = {
  added: ['Date added', [['Any time'], ['Today', within(1)], ['Last 7 days', within(7)], ['Last 30 days', within(30)], ['Longer ago', (s) => !within(30)(s)]]],
  length: ['Length', [['Any length'], ['Up to 5 seconds', (s) => lasts(s) < 5.05], ['5 to 30 seconds', (s) => lasts(s) >= 5.05 && lasts(s) <= 30], ['Over 30 seconds', (s) => lasts(s) > 30]]],
  size: ['File size', [['Any size'], ['Up to 512 KB', (s) => s.bytes <= 512 * KB], ['512 KB to 5 MB', (s) => s.bytes > 512 * KB && s.bytes <= 5 * MB], ['Over 5 MB', (s) => s.bytes > 5 * MB]]],
  format: ['File format', [['Any format'], ...FORMATS.flatMap(([, all]) => all).map((f) => [f.toUpperCase(), (s) => formatOf(s) === f])]],
  key: ['On a key', [['All sounds'], ['On a key or shortcut', (s) => !!(placeOf(s) || s.trigger)], ['Not on a key yet', (s) => !placeOf(s) && !s.trigger]]],
}
let filters = {} // for each filter that is on, the number of its choice
const query = () => $('search').value.trim().toLowerCase()
const fits = (s) => `${s.name} ${s.video_title} ${s.author}`.toLowerCase().includes(query()) && Object.entries(filters).every(([f, n]) => FILTERS[f][1][n][1](s))
function inOrder(list) {
  const by = ORDERS[config.sort]?.[1]
  return by ? [...list].sort(by) : config.sort === 'old' ? [...list].reverse() : list
}
/** Makes sure that a new sound can be seen. */
function reveal(s) {
  if (!fits(s)) { filters = {}; $('search').value = '' }
  showGrid()
}
function noFilters() { filters = {}; showFilters(); showGrid() }
function showFilters() {
  const pick = (label, options, now, change) => h('label', {}, h('span', { className: 'soft' }, label), h('select', { onchange: (e) => change(e.target.value) }, options.map(([id, text]) => h('option', { value: id, selected: String(id) === String(now) }, text))))
  $('filters').replaceChildren(
    pick('Sort by', Object.entries(ORDERS).map(([id, [text]]) => [id, text]), ORDERS[config.sort] ? config.sort : 'new', (sort) => attempt(async () => { config = await call('config', { sort }); showGrid() })),
    ...Object.entries(FILTERS).filter(([f]) => f !== 'key' || !lite()).map(([f, [label, choices]]) => pick(label, choices.map(([text], n) => [n, text]), filters[f] ?? 0, (n) => { if (+n) filters[f] = +n; else delete filters[f]; showGrid() })),
    h('button', { type: 'button', id: 'nofilters', onclick: noFilters }, icon('close', 16), 'Clear filters'))
}
$('filters').onbeforetoggle = (e) => { if (e.newState === 'open') { showFilters(); showGrid() } }
$('filters').ontoggle = (e) => {
  if (e.newState !== 'open') return
  // Under its button, but never outside of the window.
  const box = $('filters'), at = $('filter').getBoundingClientRect()
  box.style.left = Math.max(8, Math.min(at.left, innerWidth - box.offsetWidth - 8)) + 'px'
  box.style.top = Math.max(8, Math.min(at.bottom + 8, innerHeight - box.offsetHeight - 8)) + 'px'
}
$('sounds').addEventListener('scroll', () => $('filters').hidePopover())
addEventListener('resize', () => $('filters').hidePopover())

// ---- backups and packs ----
let packing = null // what shows how far it is
/** One thing at a time, and its button says how far it is. */
async function pack(button, text, work) {
  if (packing) return
  const was = [...button.childNodes]
  packing = (part) => { button.textContent = `${text} ${Math.round(part * 100)}%` }
  button.disabled = true; packing(0)
  try { return await work() } finally { packing = null; button.disabled = false; button.replaceChildren(...was) }
}
const many = (n) => `${n} ${n === 1 ? 'sound' : 'sounds'}`
const fileName = (path) => path.split('\\').pop()
const today = () => { const d = new Date(), two = (n) => String(n).padStart(2, '0'); return `${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())}` }
async function backUp(button) {
  const to = await call('where_to', { name: `Synesthesia backup ${today()}` })
  if (!to) return
  const r = await pack(button, 'Saving', () => call('back_up', { to }))
  if (r) note(`Your backup is ready: ${many(r.count)} and your settings, ${sizeOf(r.bytes)}.`)
}
/** Shows what is in a backup or a pack, and adds it if the person wants that. `from` is { path } or { upload }. */
async function openPack(from) {
  const box = $('ask'), done = () => from.upload && call('drop_upload', from).catch(() => {})
  let p
  try { p = await call('look_in', from) } catch (e) { done(); throw e }
  if (document.querySelector('dialog[open]')) { done(); return note('Close this first, then open the file again.') }
  const backup = p.kind === 'backup', n = p.names.length
  let settings = p.settings, added = false
  const go = h('button', { className: 'main', onclick: () => attempt(async () => {
    const r = await pack(go, backup ? 'Restoring' : 'Adding', () => call('unpack', { ...from, settings }))
    if (!r) return
    added = true; box.close()
    await loadState(); showChecks()
    for (const s of sounds.filter((s) => r.added.includes(s.id)).slice(0, 1)) reveal(s)
    await loadDeck(); showGrid(); if (!$('settings').hidden) showSettings()
    const says = [r.added.length ? `${many(r.added.length)} ${r.added.length === 1 ? 'is' : 'are'} ${backup ? 'back' : 'added'}.` : backup && !r.failed ? 'All sounds of this backup are here.' : '',
      backup && settings && !r.problem ? 'Your settings are back too.' : '', r.failed ? `${many(r.failed)} couldn’t be read.` : '', r.problem]
    note(says.filter(Boolean).join(' '), !!(r.failed || r.problem))
  }) }, icon(backup ? 'restore' : 'import'), backup ? 'Restore' : n === 1 ? 'Add the sound' : `Add ${many(n)}`)
  const made = new Date(p.made * 1000).toLocaleDateString([], { dateStyle: 'long' })
  box.replaceChildren(h('h2', {}, backup ? 'Restore this backup?' : `Add “${p.name}”?`),
    h('p', { className: 'soft' }, `Made on ${made}, with ${many(n)}, ${sizeOf(p.bytes)}.${p.here ? ` ${p.here === n ? 'All of them are' : p.here === 1 ? 'One of them is' : `${p.here} of them are`} here already and ${p.here === 1 ? 'stays' : 'stay'} as ${p.here === 1 ? 'it is' : 'they are'}.` : ''}`),
    n ? h('ul', { className: 'names' }, p.names.map((name) => h('li', {}, name))) : '',
    p.settings ? h('label', { className: 'check' }, h('input', { type: 'checkbox', checked: true, onchange: (e) => (settings = e.target.checked) }), 'Also bring back my settings') : '',
    h('div', {}, h('button', { onclick: () => box.close() }, 'Cancel'), go))
  box.oncancel = (e) => { if (packing) e.preventDefault() }
  box.onclose = () => { box.onclose = box.oncancel = null; if (!added) done() }
  box.showModal(); go.focus()
}

let chosen = null // the ids of the sounds that are selected, while selecting
function choose(on) { chosen = on ? new Set() : null; showGrid() }
function showChoosing() {
  $('choosing').hidden = !chosen
  $('select').hidden = !sounds.length || !!chosen
  if (!chosen) return
  for (const id of chosen) if (!sounds.some((s) => s.id === id)) chosen.delete(id)
  const shown = sounds.filter(fits), hidden = chosen.size - shown.filter((s) => chosen.has(s.id)).length, all = shown.length > 0 && shown.every((s) => chosen.has(s.id))
  $('choosing').replaceChildren(
    h('span', { className: 'grow' }, chosen.size ? `${many(chosen.size)} selected${hidden ? `, ${hidden} not shown here` : ''}` : 'Click the sounds you want'),
    h('button', { type: 'button', className: 'plain', onclick: () => { for (const s of shown) all ? chosen.delete(s.id) : chosen.add(s.id); showGrid() } }, all ? 'Select none' : 'Select all'),
    h('button', { type: 'button', className: 'plain', onclick: () => choose(false) }, 'Cancel'),
    h('button', { type: 'button', className: 'main', disabled: !chosen.size, onclick: () => attempt(makePack) }, icon('pack'), 'Make a pack'))
}
$('select').onclick = () => choose(true)
addEventListener('keydown', (e) => { if (e.key === 'Escape' && chosen && !drag && !e.target.matches?.('input') && !document.querySelector('dialog[open], #filters:popover-open')) choose(false) })
/** Saves the selected sounds as one file for somebody else. */
async function makePack() {
  const box = $('ask'), ids = [...chosen], size = await call('pack_size', { ids })
  let originals = false
  const name = h('input', { type: 'text', value: 'Sound pack', maxLength: 60, 'aria-label': 'Name of the pack', spellcheck: false, onkeydown: (e) => { if (e.key === 'Enter') go.click() } })
  const about = h('p', { className: 'soft' }), show = () => { about.textContent = `${many(ids.length)}, ${sizeOf(size.files + (originals ? size.originals : 0))} or less.` }
  const go = h('button', { className: 'main', onclick: () => attempt(async () => {
    const title = name.value.trim() || 'Sound pack', to = await call('where_to', { name: title })
    if (!to) return
    const r = await pack(go, 'Saving', () => call('make_pack', { to, name: title, ids, originals }))
    if (!r) return
    choose(false)
    box.replaceChildren(h('h2', {}, 'Your pack is ready'),
      h('p', { className: 'soft' }, `${fileName(r.to)} has ${many(r.count)} and is ${sizeOf(r.bytes)}. Your friend can drop it on Synesthesia, or unpack it to get normal sound files.`),
      h('div', {}, h('button', { onclick: () => box.close() }, 'Close'), h('button', { onclick: () => call('show_file', { path: r.to }) }, icon('folder', 16), 'Show it'),
        h('button', { className: 'main', title: 'Copies the file, so you can paste it in a chat', onclick: () => attempt(async () => { await call('copy_file', { path: r.to }); note('The pack is copied. Paste it in a chat with Ctrl+V.') }) }, icon('copy', 16), 'Copy file')))
  }) }, icon('pack'), 'Save the pack')
  show()
  box.replaceChildren(h('h2', {}, 'Make a pack'), about, h('label', { className: 'named' }, h('span', {}, 'Name'), name),
    h('label', { className: 'check' }, h('input', { type: 'checkbox', onchange: (e) => { originals = e.target.checked; show() } }), h('span', {}, 'Include the originals', h('small', {}, 'Then your friend can undo your edits and trim the sounds again. They can also hear the parts you cut out.'))),
    h('div', {}, h('button', { onclick: () => box.close() }, 'Cancel'), go))
  box.oncancel = (e) => { if (packing) e.preventDefault() }
  box.onclose = () => { box.onclose = box.oncancel = null }
  box.showModal(); name.select()
}

// ---- the library ----
function showGrid() {
  const list = inOrder(sounds.filter(fits)), on = Object.keys(filters).length
  $('filter').hidden = !sounds.length
  $('filter').classList.toggle('on', on > 0)
  $('filter').replaceChildren(icon('filter', 16), `Sort and filter${on ? ` (${on})` : ''}`)
  if ($('nofilters')) $('nofilters').disabled = !on
  $('count').textContent = sounds.length ? (query() || on ? `${list.length} of ${sounds.length}` : `${sounds.length} ${sounds.length === 1 ? 'sound' : 'sounds'}`) : ''
  $('searchbox').hidden = !sounds.length
  $('empty').textContent = sounds.length ? (list.length ? '' : on ? 'No sounds match your filters.' : `No sounds match “${$('search').value.trim()}”.`) : jobs.length ? '' : 'No sounds yet. Paste a YouTube link above, or drop a sound file anywhere on this window.'
  $('empty').hidden = !$('empty').textContent
  if (on && !list.length) $('empty').append(h('button', { type: 'button', onclick: noFilters }, 'Clear filters'))
  const going = jobs.map((job) => {
    const cell = h('div', { className: 'cell', 'data-job': job.id },
      h('div', { className: 'pic' }, mark(64), h('div', { className: 'bar' }, h('i'))),
      h('div', { className: 'name' }), h('div', { className: 'soft' }),
      !job.stays && h('button', { className: 'bin', style: 'opacity:1', 'aria-label': 'Stop', title: 'Stop', onclick: () => call('stop', { id: job.id }) }, icon('close', 16)))
    fillJob(cell, job)
    return cell
  })
  $('grid').replaceChildren(...going, ...list.map(cell))
  showChoosing()
}
function cell(s) {
  const at = !lite() && [placeOf(s), s.given, s.trigger?.label].filter(Boolean).join(' · ')
  const img = h('img', { src: `/media/${s.id}.jpg`, alt: '', loading: 'lazy', draggable: false, onerror: () => img.remove() })
  const listen = h('button', { className: 'listen', 'aria-label': `Listen to ${s.name}`, title: 'Listen here' }, icon('play', 16))
  const show = (on) => { listen.classList.toggle('on', on); listen.replaceChildren(icon(on ? 'stop' : 'play', 16)) }
  show(playing?.id === s.id)
  if (playing?.id === s.id) playing.over = () => show(false)
  listen.onclick = () => { if (playing?.id === s.id) return stopSound(); playSound(s, { over: () => show(false) }); show(true) }
  const pick = () => {
    const on = !chosen.has(s.id)
    on ? chosen.add(s.id) : chosen.delete(s.id)
    all.classList.toggle('chosen', on); open.setAttribute('aria-pressed', String(on)); showChoosing()
  }
  const open = h('button', { className: 'open', 'aria-pressed': chosen && String(chosen.has(s.id)), title: chosen ? 'Click to select it' : `${canDrag() ? 'Click to edit it, or drag it onto a free key' : 'Click to edit it'}\nAdded ${new Date(s.created * 1000).toLocaleString([], { dateStyle: 'medium', timeStyle: 'short' })}\n${formatOf(s).toUpperCase()}, ${sizeOf(s.bytes)}`, onclick: () => (chosen ? pick() : edit(s)), onpointerdown: (e) => chosen || grab(e, { sound: s, name: s.name }) },
      h('span', { className: 'pic' }, icon('note', 30), img, at && h('em', {}, at), h('b', {}, length(lasts(s)))),
      h('span', { className: 'name' }, s.name),
      h('span', { className: 'soft name', style: 'font-weight:400' }, [(filters.size || ['small', 'big'].includes(config.sort)) && sizeOf(s.bytes), doneTo(s).join(', ').replace(/^./, (c) => c.toUpperCase()), at || s.key || lite() ? s.author : 'Not on a key yet'].filter(Boolean).join(' \u00b7 ')))
  const all = h('div', { className: chosen ? `cell choose${chosen.has(s.id) ? ' chosen' : ''}` : 'cell', style: `--c:${colorOf(s)}` }, open, listen,
    chosen ? h('i', { className: 'tick' }, icon('check', 16)) : h('button', { className: 'bin', 'aria-label': `Delete ${s.name}`, title: 'Delete', onclick: () => remove(s) }, icon('trash')))
  return all
}
$('search').oninput = showGrid
$('search').onkeydown = (e) => { if (e.key === 'Escape') { $('search').value = ''; showGrid() } }
$('folder').onclick = () => attempt(() => call('open_folder'))

/** Everything the editor can change, the way app.rs wants it. */
const fieldsOf = (s) => ({ id: s.id, name: s.name, start: s.start, end: s.end, volume: s.volume, press: s.press, thumbnail: s.thumbnail, finish: { normalize: s.normalize, fry: s.fry, nuke: s.nuke, low: s.low, pops: s.pops, amount: s.amount, fry_amount: s.fry_amount, ...mixOf(s) }, format: formatOf(s), trigger: s.trigger, base: s.base })
const swap = (s) => { sounds = sounds.map((x) => (x.id === s.id ? s : x)) }

function remove(s) {
  const at = placeOf(s), box = $('ask')
  const go = h('button', { className: 'main', onclick: async () => {
    go.disabled = true
    if (playing?.id === s.id) stopSound()
    await attempt(async () => { await call('delete', { id: s.id }); sounds = sounds.filter((x) => x.id !== s.id); note(`“${s.name}” moved to the Recycle Bin`) })
    box.close(); showGrid(); loadDeck()
  } }, icon('trash'), 'Delete')
  box.replaceChildren(h('h2', {}, 'Delete this sound?'),
    h('p', { className: 'soft' }, `“${s.name}” goes to the Recycle Bin${at ? `, and its key (${at}) is free again` : s.key && lite() ? ', and its key is taken off your device' : ''}${s.trigger && !lite() ? `. ${s.trigger.label} is free again too` : ''}${s.given ? `. It stays in the list of ${s.given} until you remove it there` : ''}.`),
    h('div', {}, h('button', { onclick: () => box.close() }, 'Keep'), go))
  box.showModal()
}

// ---- the editor ----
const DISCORD = 5 // seconds, a little under what its soundboard takes
const STILL = 900 // how many milliseconds a handle is held still before the waveform zooms in
let previews = 0 // every preview gets an address of its own, so an old one is never played
/** `fresh` means that the key was made somewhere else, so the sound goes away again if it isn’t saved. */
function edit(s, wanted = null, fresh = false) {
  stopSound()
  const box = $('editor'), total = s.seconds, least = Math.min(0.1, total)
  const on = Object.fromEntries(EFFECTS.map((e) => [e, !!s[e]])), mix = mixOf(s)
  const how = { fry: s.fry_amount, low: s.amount } // how much of these two
  let { start, end, volume, press, thumbnail, normalize } = s, head = start, keys = s.trigger ?? wanted
  const at = placeOf(s), plan = planned(), device = board(), to = { ...goal(), trigger: null }
  const deck = boards.some((b) => b.kind === 'streamdeck'), paste = app() && !device.direct
  const adds = !lite() && !own() && !device.missing && (!at || app()) // a soundboard can have it besides the key
  // Adding from here can make a new page as well, so it says so here too.
  const news = plan?.kind === 'new_page' ? explain(plan, pages[plan.after], at ? 'the other key' : 'this sound')
    : at || !plan ? '' : plan.kind === 'full' ? plan.why : `Add puts it on ${pageName(pages[plan.page])}, key ${keyNumber(pages[plan.page], plan.key)}`

  const name = h('input', { type: 'text', id: 'editor-title', value: s.name, maxLength: 60, 'aria-label': 'Name', spellcheck: false, oninput: () => (base = null) })
  // A name that was made for a copy keeps up with its effects, until the person types another one.
  let base = s.base
  const rename = () => { if (base != null) name.value = nameFor(base, { ...on, ...mix }, sounds.filter((x) => x.id !== s.id)).name }
  const canvas = h('canvas'), line = h('div', { className: 'head-line' })
  const grip = (label, get, set) => {
    const el = h('div', { className: 'grip', role: 'slider', tabIndex: 0, 'aria-label': label, 'aria-valuemin': 0, 'aria-valuemax': total, title: 'Hold it still to zoom in' })
    el.onpointerdown = (e) => {
      e.stopPropagation()
      if (e.button) return
      el.setPointerCapture(e.pointerId)
      const r = wave.getBoundingClientRect(), spot = place(get())
      // Taking a handle at its side doesn’t move it.
      held = { get, set, off: e.clientX - r.left - spot * r.width, x: e.clientX, still: e.clientX, since: performance.now(), close: false }
      anchor = { at: get(), spot }
      loadDetail(); animate()
    }
    el.onpointermove = (e) => {
      if (!held || !el.hasPointerCapture(e.pointerId) || e.clientX === held.x) return
      held.x = e.clientX
      if (Math.abs(held.x - held.still) > 8) { held.still = held.x; held.since = performance.now() }
      follow()
    }
    el.onpointerup = el.onpointercancel = el.onlostpointercapture = () => (held = null)
    el.onclick = (e) => e.stopPropagation()
    el.onkeydown = (e) => { const d = { ArrowLeft: -1, ArrowDown: -1, ArrowRight: 1, ArrowUp: 1 }[e.key]; if (d) { e.preventDefault(); set(get() + d * (e.ctrlKey ? 0.01 : e.shiftKey ? 1 : 0.1)) } }
    return el
  }

  // The part of the sound that the waveform shows. It zooms in on a handle that is held still, and out again when it is let go.
  const view = { from: 0, width: total }, near = Math.min(4, total / 4)
  const place = (t) => (t - view.from) / view.width
  let held = null // the handle that is being dragged
  let anchor = { at: 0, spot: 0 } // this time stays at this spot while zooming
  let moving = 0, before = 0
  /** How far the pointer has the handle, where 0 to 1 is inside the waveform. */
  const spotOf = () => { const r = wave.getBoundingClientRect(); return (held.x - held.off - r.left) / r.width }
  function follow() {
    const spot = Math.max(0, Math.min(1, spotOf()))
    anchor = { at: view.from + spot * view.width, spot }
    held.set(anchor.at)
  }
  function animate() { if (!moving) { before = performance.now(); moving = requestAnimationFrame(frame) } }
  function frame(now) {
    moving = 0
    if (!box.open) return
    const passed = Math.max(0, Math.min(50, now - before)); before = now
    if (held && now - held.since > STILL) held.close = true
    const goal = held?.close ? near : total
    if (view.width !== goal) {
      const ratio = goal / view.width, part = matchMedia('(prefers-reduced-motion: reduce)').matches ? 1 : 1 - Math.exp(-passed / 70)
      view.width = Math.abs(ratio - 1) < 0.005 ? goal : view.width * ratio ** part
      view.from = Math.max(0, Math.min(total - view.width, anchor.at - anchor.spot * view.width))
      moved()
    } else if (held?.close) {
      // Dragging past the side goes on to what is next to it, faster when it is further.
      const spot = spotOf(), past = spot < 0 ? spot : spot > 1 ? spot - 1 : 0
      if (past && Math.abs(held.get() - anchor.at) < 1e-6) {
        view.from = Math.max(0, Math.min(total - view.width, view.from + Math.max(-1, Math.min(1, past * 8)) * view.width * (passed / 1000)))
        follow()
      }
    }
    if (held || view.width !== total) moving = requestAnimationFrame(frame)
  }
  // Zoomed in, the 400 bars of the whole sound are not enough.
  let detail = null, loading = null
  const loadDetail = () => (loading ??= call('waveform', { id: s.id }).then(() => fetch(`/media/${s.id}.waveform`)).then((r) => r.arrayBuffer()).then((b) => { if (b.byteLength) detail = new Uint8Array(b); if (box.open) draw() }).catch(() => {}))

  // While a part is cut for Discord, it keeps its length and moves as a whole.
  let discord = formatOf(s) === 'mp3' && total / mix.speed > DISCORD + 0.01 && Math.abs((end - start) / mix.speed - DISCORD) < 0.01, was = null
  const cutTo = (a, b) => { start = Math.max(0, a); end = Math.min(total, b); head = start; moved() }
  const moveTo = (v) => { const long = end - start; v = Math.max(0, Math.min(v, total - long)); cutTo(v, v + long) }
  const setStart = (v) => { if (discord) return moveTo(v); start = Math.max(0, Math.min(v, end - least)); head = start; moved() }
  const setEnd = (v) => { if (discord) return moveTo(v - end + start); end = Math.min(total, Math.max(v, start + least)); moved() }
  const left = grip('Start', () => start, setStart), right = grip('End', () => end, setEnd)
  /** The part between the handles, to take hold of anywhere. */
  const part = h('div', { className: 'part', title: 'Drag it to choose another part. Hold it still to zoom in' })
  let slid = false // whether the last press moved it, because then it wasn’t a click
  part.onpointerdown = (e) => {
    if (e.button) return
    part.setPointerCapture(e.pointerId); slid = false
    const r = wave.getBoundingClientRect(), spot = (e.clientX - r.left) / r.width, into = view.from + spot * view.width - start
    held = { get: () => start + into, set: (v) => moveTo(v - into), off: 0, x: e.clientX, still: e.clientX, since: performance.now(), close: false }
    anchor = { at: start + into, spot }
    loadDetail(); animate()
  }
  part.onpointermove = (e) => {
    if (!held || !part.hasPointerCapture(e.pointerId) || (!slid && Math.abs(e.clientX - held.x) < 4)) return
    slid = true; held.x = e.clientX
    if (Math.abs(held.x - held.still) > 8) { held.still = held.x; held.since = performance.now() }
    follow()
  }
  part.onpointerup = part.onpointercancel = part.onlostpointercapture = () => { if (held?.close) slid = true; held = null }
  part.onclick = (e) => { if (slid) e.stopPropagation() }
  const wave = h('div', { className: 'wave', onclick: (e) => { head = Math.max(start, Math.min(where(e), end - 0.05)); play(true) } }, canvas, part, line, left, right)
  const where = (e) => { const r = wave.getBoundingClientRect(); return view.from + Math.max(0, Math.min(1, (e.clientX - r.left) / r.width)) * view.width }

  const field = (label, get, set) => { const i = h('input', { type: 'text', 'aria-label': label, onchange: () => { const v = seconds(i.value); if (v !== null) set(v); i.value = fine(get()) }, onkeydown: (e) => { if (e.key === 'Enter') { e.preventDefault(); i.blur() } } }); return i }
  const from = field('Start', () => start, setStart), until = field('End', () => end, setEnd)
  const long = h('span', { className: 'soft grow' })
  const button = h('button', { onclick: () => play() })
  const here = (label, set) => h('button', { className: 'plain', title: 'Uses the white line', onclick: () => set(head) }, label)

  function draw() {
    const r = wave.getBoundingClientRect(), scale = devicePixelRatio, most = Math.floor(r.width / 3), shown = view.width / total
    canvas.width = r.width * scale; canvas.height = r.height * scale
    const data = detail && s.peaks.length * shown < most ? detail : s.peaks, n = data.length
    const c = canvas.getContext('2d'), bars = Math.max(1, Math.min(Math.floor(n * shown), most)), loudest = Math.max(10, ...s.peaks), step = canvas.width / bars, long = view.width / bars
    const paint = c.createLinearGradient(place(start) * canvas.width, 0, place(end) * canvas.width, 0)
    COLORS.forEach((color, i) => paint.addColorStop(i / 4, color))
    // Bars belong to a time and not to a spot, so they keep their height while the view moves.
    const first = Math.floor(view.from / long + 1e-6)
    for (let i = first; i * long < view.from + view.width - 1e-6; i++) {
      const a = Math.floor(((i * long) / total) * n + 1e-6), b = Math.max(a + 1, Math.floor((((i + 1) * long) / total) * n + 1e-6))
      let top = 0
      for (let j = a; j < b && j < n; j++) top = Math.max(top, data[j])
      const t = (i + 0.5) * long, tall = Math.max(2 * scale, Math.min(1, top / loudest) * canvas.height * 0.86)
      c.fillStyle = t >= start && t <= end ? paint : '#444852'
      c.beginPath(); c.roundRect(place(i * long) * canvas.width, (canvas.height - tall) / 2, Math.max(1, step - 1.2 * scale), tall, scale); c.fill()
    }
  }
  /** Puts something at its time, or hides it when that isn’t in view. */
  const put = (el, t) => { const p = place(t); el.style.left = p * 100 + '%'; el.style.visibility = p < -0.001 || p > 1.001 ? 'hidden' : '' }
  function moved() {
    put(left, start); put(right, end); put(line, head)
    const a = Math.max(0, Math.min(1, place(start))), b = Math.max(0, Math.min(1, place(end)))
    part.hidden = !discord || end - start >= total - 0.001; part.style.left = a * 100 + '%'; part.style.width = (b - a) * 100 + '%'
    left.setAttribute('aria-valuenow', start.toFixed(2)); right.setAttribute('aria-valuenow', end.toFixed(2))
    from.value = fine(start); until.value = fine(end); long.textContent = length((end - start) / mix.speed)
    if (playing?.made) { if (playing.start !== start || playing.end !== end) stopSound() } // that one was made for another part
    else if (playing) { playing.end = end; if (audio.currentTime < start) audio.currentTime = start }
    draw()
  }
  let measuring = 0 // counts up, so an old measurement doesn't start anything
  const gains = new Map()
  /** What saving would do to the loudness of this part. */
  async function gainNow() {
    if (!normalize) return 1
    if (s.normalize && !hasEffects(s) && start === s.start && end === s.end) return s.gain
    const part = start + ' ' + end
    if (!gains.has(part)) gains.set(part, await call('gain', { id: s.id, start, end }))
    return gains.get(part)
  }
  const finishing = () => ({ normalize, ...on, amount: how.low, fry_amount: how.fry, ...mix })
  let made = { key: '', url: null, pops: 0 }, making = Promise.resolve()
  /** What to play for this part: the original at another level, or a preview with the effects. */
  async function ready() {
    if (!hasEffects({ ...on, ...mix })) return { gain: await gainNow(), made: null }
    const want = { id: s.id, start, end, finish: finishing() }, key = JSON.stringify(want)
    // One at a time, because only the last one is kept.
    const mine = making.catch(() => {}).then(async () => {
      if (made.key !== key) { made = { key: '', url: null }; const { pops } = await call('preview', want); made = { key, pops, url: `/media/${s.id}.preview?${++previews}` } }
      return { gain: 1, made: made.url }
    })
    making = mine
    return mine
  }
  let ask = false // whether Remove pops was just pressed, so it says what it found
  const switches = {}
  const effect = (name, text, title) => (switches[name] = h('button', { className: 'effect', title, 'aria-pressed': String(on[name]), onclick: () => {
    on[name] = !on[name]
    if (on[name] && name === 'nuke') on.fry = false // nuking is frying, but much worse
    if (on[name] && name === 'fry') on.nuke = false
    for (const [n, b] of Object.entries(switches)) b.setAttribute('aria-pressed', on[n])
    showMuch(); rename()
    stopSound(); if (measuring % 2) measuring++
    ask = name === 'pops' && on.pops
    label()
    if (on[name]) { head = start; play() } // so you hear right away what it did
  } }, icon(name, 16), text))
  const again = () => { head = start; play() }
  const quiet = () => { stopSound(); if (measuring % 2) measuring++; label() }
  // How much of an effect. It slides out of its button, like the volume of a video player.
  const strength = (name, text) => {
    const bar = slider(how[name], text, (v) => { how[name] = v; quiet() }, again)
    bar.classList.add('much'); bar.title = 'Further to the right is worse'
    return bar
  }
  const much = { fry: strength('fry', 'How deep fried it is'), low: strength('low', 'How low the quality is') }
  const showMuch = () => { for (const [name, bar] of Object.entries(much)) { bar.classList.toggle('out', on[name]); bar.inert = !on[name] } }
  showMuch()
  // Effects with a slider. Their button turns them on and off, and the slider remembers where it was.
  function tune(name, text, title, sliders) {
    const parts = Object.fromEntries(sliders.map((x) => [x.key, mix[x.key] === PLAIN[x.key] ? x.usual : mix[x.key]]))
    let out = sliders.some((x) => mix[x.key] !== PLAIN[x.key])
    const set = () => { const before = mix.speed; for (const x of sliders) mix[x.key] = out ? parts[x.key] : PLAIN[x.key]; if (mix.speed !== before) paced(before); rename() }
    const bars = sliders.map((x) => {
      const bar = slider(parts[x.key], x.label, (v) => { parts[x.key] = v; set(); quiet() }, again, x)
      bar.classList.add('much'); if (x.says) bar.prepend(h('span', { className: 'soft' }, x.says))
      return bar
    })
    const show = () => { toggle.setAttribute('aria-pressed', String(out)); for (const b of bars) { b.classList.toggle('out', out); b.inert = !out } }
    const toggle = h('button', { className: 'effect', title, onclick: () => { out = !out; show(); set(); quiet(); if (out) again() } }, icon(name, 16), text)
    show()
    return h('span', { className: 'tune' }, toggle, ...bars)
  }
  /** At another speed, five seconds for Discord are another part of the original. */
  function paced(before) {
    if (discord) {
      const now = (end - start) / before
      if (Math.abs(now - DISCORD) < 0.01 || (end - start) / mix.speed > DISCORD) { const long = Math.min(total, DISCORD * mix.speed), a = Math.min(start, total - long); return cutTo(a, a + long) }
    }
    moved()
  }
  const signed = (v) => (v > 0 ? '+' : '') + v, sec = (v) => v.toFixed(1) + ' s'
  const label = (wait) => button.replaceChildren(icon(playing || wait ? 'stop' : 'play', 16), wait ? (on.nuke ? 'Nuking' : on.fry ? 'Frying' : on.low ? 'Ruining' : on.pops ? 'Cleaning' : hasEffects(mix) ? 'Mixing' : 'Measuring') : playing ? 'Stop' : 'Listen')
  async function play(jump = false) {
    if (measuring % 2) { measuring++; return label() }
    if (playing && !jump) return stopSound()
    const mine = ++measuring
    const slow = setTimeout(() => measuring === mine && label(true), 150)
    const sound = await attempt(ready)
    clearTimeout(slow)
    if (measuring !== mine) return
    measuring++
    if (!sound || !box.open) return label()
    if (ask) { ask = false; note(made.pops ? `Removed ${made.pops} ${made.pops === 1 ? 'pop' : 'pops'}.` : 'No pops found in this part.') }
    if (head < start || head >= end - 0.05) head = start
    playSound(s, { ...sound, from: head, start, end, volume, speed: mix.speed, tick: (t) => { head = Math.max(start, t); put(line, head) }, over: () => { if (head >= end - 0.1) head = start; put(line, head); label() } })
    label()
  }

  let busy = false
  const buttons = []
  async function work(job) {
    if (busy) return
    busy = true; stopSound(); buttons.forEach((b) => (b.disabled = true))
    try { await job() } catch (e) { note(e.message, true) } finally { busy = false; buttons.forEach((b) => (b.disabled = false)) }
  }
  const fields = () => ({ id: s.id, name: name.value, start, end, volume, press, thumbnail, finish: finishing(), format: format.value, trigger: keys, base })
  let back = null // undoes the save
  const save = async () => {
    const old = fieldsOf(s), changed = fresh || JSON.stringify(old) !== JSON.stringify(fields())
    const r = await call('edit', fields())
    // A key that was made on the GoXLR itself can’t become what it was.
    back = r.theirs ? () => call('undo', { id: s.id }) : changed && !fresh ? () => call('edit', old) : null
    fresh = false; swap(r.sound)
    if (r.problem) note(`Saved, but not everything could be changed. ${r.problem}`, true)
    return r
  }
  const finish = async (text, undo = null) => { box.close(); showGrid(); await loadDeck(); if (text) note(text, false, undo) }
  const act = (cls, ico, text, job) => { const b = h('button', { className: cls, onclick: () => work(job) }, ico && icon(ico), text); buttons.push(b); return b }
  const noSilence = act('', 'silence', 'Remove silence', async () => {
    const [a, b] = await call('silence', { id: s.id, start, end }), less = a - start + end - b
    if (less < 0.01) return note('There is no silence at the start or end.')
    cutTo(a, b)
    note(`Removed ${less.toFixed(less < 0.1 ? 2 : 1)} s of silence.`)
  })
  noSilence.title = 'Moves the handles to where the sound starts and ends'
  const format = h('select', { 'aria-label': 'File format', onchange: () => { if (discord && format.value !== 'mp3') { was = null; setDiscord(false) } } }, formatOptions(formatOf(s)))
  // Discord takes 5.2 seconds and 512 KB, as MP3 or OGG. A WAV of five seconds is already too big.
  const forDiscord = h('button', { className: 'effect', title: 'At most 5 seconds, as an MP3. Drag the part to choose which 5 seconds', onclick: () => {
    if (discord) { if (was) format.value = was; was = null; return setDiscord(false) }
    const cut = (end - start) / mix.speed > DISCORD + 0.005
    if (cut) { stopSound(); cutTo(start, start + DISCORD * mix.speed) }
    was = format.value; format.value = 'mp3'; setDiscord(true)
    note(cut || !part.hidden ? 'Drag the marked part to where you want it, then press Save.' : 'All of it fits. It is saved as an MP3, which Discord takes.')
  } }, icon('cut', 16), 'Trim for Discord soundboard')
  function setDiscord(yes) { discord = yes; forDiscord.setAttribute('aria-pressed', String(yes)); moved() }

  // A copy has its own edits, so one key can play the plain sound and another one the fried one.
  const copyTo = async (goal) => {
    const typed = base == null && name.value.trim() !== s.name && name.value.trim()
    const c = await call('copy', { ...fields(), ...(typed ? {} : copyName(s, { ...on, ...mix })), stays: !goal })
    if (!goal) return { sound: c }
    try { return await call('put', { id: c.id, goal }) } catch (e) { await call('discard', { id: c.id }); throw e }
  }
  const another = at && !app() && !device.missing ? act('', 'plus', 'Add to another key', async () => {
    const done = await copyTo(to)
    sounds.unshift(done.sound); picked = viewed = null
    if (done.moved) await loadState()
    await finish(); placed(done, device.name, false, done.moved ? null : () => call('delete', { id: done.sound.id }))
  }) : null
  if (another) another.title = `Keeps this key as it is saved, and puts what you hear now on another one. ${plan ? explain(plan, pages[plan.page ?? plan.after], 'the other key').replace(/^The other key goes/, 'It goes') : ''}`
  const spare = lite() || own() ? act('', 'copy', 'Save as a copy', async () => {
    const { sound } = await copyTo(null)
    sounds.unshift(sound); await finish(`“${sound.name}” is saved as a copy.${own() ? ' Open it to choose its own shortcut.' : ''}`)
  }) : null
  if (spare) spare.title = 'Keeps this sound as it is saved, and makes another one of what you hear now'

  box.replaceChildren(
    h('div', { className: 'title' }, name, s.video && h('button', { className: 'plain', title: 'Open the video on YouTube', onclick: () => call('open_video', { id: s.id }) }, icon('link', 16), 'YouTube'),
      h('button', { className: 'plain square', 'aria-label': 'Close', title: 'Close', onclick: () => box.close() }, icon('close'))),
    wave,
    h('div', { className: 'transport' }, button, long, here('Start here', setStart), here('End here', setEnd), h('label', {}, 'From', from), h('label', {}, 'to', until)),
    h('div', { className: 'effects cuts' }, noSilence, forDiscord, h('span', { className: 'grow' }), h('label', {}, 'File format', format)),
    h('div', { className: 'effects cuts' },
      effect('pops', 'Remove pops', 'Takes out clicks and pops'),
      h('span', { className: 'tune' }, effect('fry', 'Deep fry', 'Far too much bass, distortion and crunch'), much.fry),
      effect('nuke', 'Nuke it', 'Deep fry, but much harsher'),
      h('span', { className: 'tune' }, effect('low', 'Low quality', 'Like a tiny MP3 over an old phone'), much.low)),
    h('div', { className: 'effects' },
      tune('speed', 'Speed', 'Faster or slower, at the same pitch', [{ key: 'speed', label: 'Speed', usual: 1.25, min: 0.5, max: 2, step: 0.05, text: (v) => v.toFixed(2) + '×' }]),
      tune('pitch', 'Pitch', 'Higher or lower, at the same speed', [{ key: 'pitch', label: 'Pitch in semitones', usual: 5, min: -12, max: 12, text: signed }]),
      tune('boost', 'Boost', 'Louder than the original. Peaks are kept from crackling', [{ key: 'boost', label: 'Boost in dB', usual: 6, min: 1, max: 20, text: (v) => `+${v} dB` }]),
      tune('fade', 'Fade', 'Starts and ends softly', [
        { key: 'fade_in', label: 'Fade in', says: 'In', usual: Math.min(1, Math.round(total * 2) / 10), min: 0, max: 5, step: 0.1, text: sec },
        { key: 'fade_out', label: 'Fade out', says: 'Out', usual: Math.min(1, Math.round(total * 2) / 10), min: 0, max: 5, step: 0.1, text: sec }])),
    lite() ? '' : h('div', { className: 'pair' },
      h('label', {}, h('span', {}, 'Volume'), slider(volume, 'Volume', (v) => { volume = v; if (playing) audio.volume = v / 100 })),
      h('label', {}, h('span', {}, 'When you press the key'), pressSelect(press, (v) => (press = v)))),
    h('div', { className: 'pair low' },
      !lite() && h('div', {}, h('span', {}, 'Shortcut or pad'), catcher(keys, s.id, (t) => (keys = t))),
      h('div', { className: 'checks' },
        deck && s.video && h('label', { className: 'check', title: 'Shows the video’s thumbnail as the picture of its Stream Deck key' }, h('input', { type: 'checkbox', checked: thumbnail, onchange: (e) => (thumbnail = e.target.checked) }), 'Thumbnail on the key'),
        h('label', { className: 'check', title: 'Makes the sound about as loud as other sounds' }, h('input', { type: 'checkbox', checked: normalize, onchange: (e) => { normalize = e.target.checked; stopSound() } }), 'Normalize sound level'))),
    h('div', { className: 'foot' },
      at ? act('', null, 'Take off the key', async () => {
        const goal = goalOf(s)
        swap(await call('take_off', { id: s.id })); fresh = false
        await finish(`The key is free again. “${s.name}” is kept here.`, () => call('undo', { id: s.id, goal }))
      }) : null,
      h('span', { className: 'grow soft' }, [at, fresh && 'Your own file isn’t changed.', news].filter(Boolean).join('. ').replace('..', '.')),
      another, spare,
      act(adds ? '' : 'main', null, 'Save', async () => { const r = await save(); await finish(r.problem ? '' : 'Saved.', back) }),
      !adds ? null : act('main', 'plus', `Add to ${device.name}`, async () => {
        await save()
        const done = await call('put', { id: s.id, goal: to }); swap(done.sound); picked = viewed = null
        if (done.moved) await loadState()
        await finish(); placed(done, device.name, paste)
      })))
  box.onclose = () => {
    if (fresh) { sounds = sounds.filter((x) => x.id !== s.id); call('discard', { id: s.id }).catch(() => {}); showGrid() }
    stopSound(); held = null; call('forget').catch(() => {}); catching?.stop(); removeEventListener('resize', draw)
  }
  box.oncancel = (e) => { if (busy) e.preventDefault() }
  box.onkeydown = (e) => { if (e.key === ' ' && !e.target.matches('input, button, select')) { e.preventDefault(); play() } }
  addEventListener('resize', draw)
  label(); box.showModal(); setDiscord(discord); button.focus()
  findBooms(s)
}

// ---- the video in the browser ----
/** The hotkey or its Stream Deck key was pressed: the link of the video that is open, or why there is none. */
function gotLink({ link, problem }) {
  if (problem) return note(problem, true)
  $('link').value = link
  if (document.querySelector('dialog[open]')) return note('The link of your video is filled in. You see it when you close this.')
  view('sounds'); $('link').focus()
  note('The link of the video you’re watching is filled in.')
}
/** The Stream Deck that gets the key: the one in use, or the first there is. */
const linkBoard = () => (board().kind === 'streamdeck' ? board() : boards.find((b) => b.kind === 'streamdeck'))
function linkCard() {
  const b = linkBoard(), plan = b && planned(b), on = pages.find((p) => p.keys.some((k) => k.id === config.link_deck))
  let where = b?.problem, button = null
  if (on) {
    const k = on.keys.find((k) => k.id === config.link_deck)
    where = `It is on ${pageName(on)}, key ${keyNumber(on, [k.col, k.row])}. It also opens Synesthesia when that is closed.`
    button = h('button', { onclick: (e) => work(e.target, async () => { config = await call('link_off_deck'); await loadDeck(); note('The key is free again.') }) }, 'Take off')
  } else if (b) {
    if (plan) where = `Does the same, and also opens Synesthesia when that is closed. ${plan.kind === 'here' ? `It goes on ${pageName(pages[plan.page])}, key ${keyNumber(pages[plan.page], plan.key)}. For another key, click that one under Sounds first.` : plan.kind === 'full' ? plan.why : explain(plan, pages[plan.after], 'this button')}`
    button = h('button', { disabled: !plan || plan.kind === 'full', onclick: (e) => work(e.target, async () => {
      const r = await call('link_on_deck', { goal: { device: b.id, spot: b === board() ? picked : null, may_move: !!plan.moves, trigger: null } })
      config = r.config; picked = viewed = null
      if (r.moved) await loadState() // the sound that moved has a new key
      await loadDeck()
      note(`The button is on your Stream Deck.${r.warning ? ' ' + r.warning : ''}`, !!r.warning)
    }) }, icon('plus', 16), 'Add to Stream Deck')
  }
  const work = async (el, job) => { el.disabled = true; await attempt(job); showLinkCard() }
  const row = (title, small, control) => h('div', { className: 'row' }, h('span', {}, title, h('small', {}, small)), control)
  return h('section', { className: 'card', id: 'linkcard' }, h('h2', {}, icon('link', 20), 'Link of the video you’re watching'),
    row('Hotkey', 'Press it while a YouTube video is open in your browser, and Synesthesia opens with its link filled in. The video has to be in the tab that is showing.',
      catcher(config.link_key, 'link', async (trigger) => { config = await call('link_key', { trigger }); setTimeout(showLinkCard) })),
    b && row('Stream Deck button', where, button))
}
/** Draws it again, for when the Stream Deck or the hotkey has changed. */
function showLinkCard() { if (!$('settings').hidden && !catching) $('linkcard')?.replaceWith(linkCard()) }

// ---- settings ----
function showSettings() {
  const set = (patch) => attempt(async () => { config = await call('config', patch) })
  const row = (title, small, control) => h('div', { className: 'row' }, h('span', {}, title, small && h('small', {}, small)), control)
  /** `change` returns what it is afterwards. */
  const toggle = (label, on, change) => h('input', { type: 'checkbox', className: 'switch', role: 'switch', checked: !!on, 'aria-label': label, onchange: async (e) => { const box = e.target; const now = await attempt(() => change(box.checked)); box.checked = on = now ?? on } })
  const card = (ico, title, ...rest) => h('section', { className: 'card' }, h('h2', {}, icon(ico, 20), title), ...rest)
  const usualName = usual === null ? 'Windows default' : usual === '' ? 'Windows default' : outputs.find((o) => o.id === usual)?.name ?? 'an output that isn’t plugged in'
  const choices = [['same', 'Same as my other sounds'], ['', 'Windows default'], ...outputs.map((o) => [o.id, o.name])]
  if (!choices.some(([id]) => id === config.output)) choices.push([config.output, 'An output that isn’t plugged in'])

  $('settings').replaceChildren(h('div', { className: 'narrow' },
    !lite() && card('sounds', 'New sounds',
      row('Volume', 'You can change it for each sound later.', slider(config.volume, 'Volume', null, (volume) => set({ volume }))),
      row('When you press the key', null, pressSelect(config.press, (press) => set({ press }))),
      row('Play through', `Your other sounds play through ${usualName}. A change is used the next time a sound is added or saved.`,
        h('select', { 'aria-label': 'Play through', onchange: (e) => set({ output: e.target.value }) }, choices.map(([id, name]) => h('option', { value: id, selected: id === config.output }, name))))),
    linkCard(),
    card('folder', 'Files',
      row('Sounds folder', config.folder, h('button', { onclick: () => attempt(async () => { const c = await call('pick_folder'); if (c) { config = c; showSettings() } }) }, icon('folder', 16), 'Change')),
      h('p', { className: 'soft' }, 'A new folder is used for new sounds. Sounds you already have stay where they are' + (lite() ? '.' : ', because your keys play them from there.'))),
    Object.assign(card('backup', 'Backup',
      row('Back up', 'Saves one file with all your sounds, their originals and edits, and your settings.' + (lite() ? '' : ' It leaves out the pages and keys of your Stream Deck, which its own app can back up.'), h('button', { onclick: (e) => attempt(() => backUp(e.currentTarget)) }, icon('backup', 16), 'Back up')),
      row('Restore', 'Brings back what is missing. Sounds you already have stay as they are.', h('button', { onclick: () => attempt(async () => { const path = await call('pick_backup'); if (path) await openPack({ path }) }) }, icon('restore', 16), 'Restore'))), { id: 'backup' }),
    card('window', 'Synesthesia on this PC',
      row(setup.here ? 'Installed' : setup.start_menu ? 'Another copy is installed' : 'Not installed',
        setup.here ? 'You can open it from the Start menu, and remove it under Installed apps in Windows.' : setup.start_menu ? 'This one is running from another folder. Installing replaces the installed copy with this one.' : 'Installing puts it in the Start menu, on the desktop and under Installed apps.',
        setup.here ? null : h('button', { onclick: install }, setup.start_menu ? 'Install this one' : 'Install')),
      row(lite() ? 'Lite version' : 'Full version',
        lite() ? 'Only downloads and edits sounds. Full also puts them on a Stream Deck, GoXLR, keyboard, MIDI pad or virtual soundboard.' : 'Lite only downloads and edits sounds, without devices and soundboards. Keys on a Stream Deck or GoXLR keep working then, but shortcuts and pads stop until you switch back.',
        h('button', { onclick: (e) => { e.target.disabled = true; attempt(() => changeEdition(!lite())).then(() => (e.target.disabled = false)) } }, lite() ? 'Switch to Full' : 'Switch to Lite')),
      row(lite() ? 'Keep the hotkey working when the window is closed' : 'Keep shortcuts and pads working when the window is closed', lite() ? 'Synesthesia then stays next to the clock, if you have chosen a hotkey.' : 'Synesthesia then stays next to the clock, if you use any shortcut or pad.', toggle('Keep shortcuts and pads working', config.background, async (on) => (config = await call('config', { background: on })).background)),
      setup.start_menu && row('Start with Windows', lite() ? 'Opens in the background, so the hotkey works right away.' : 'Opens in the background, so shortcuts and pads work right away.', toggle('Start with Windows', setup.autostart, async (on) => (setup = await call('autostart', { on })).autostart)),
      setup.start_menu && row('Shortcut on the desktop', null, toggle('Shortcut on the desktop', setup.desktop, async (on) => (setup = await call('desktop', { on })).desktop)),
      !lite() && row('Button at the top', 'Choose what it opens. Automatic is the Stream Deck app when a Stream Deck is connected, or else the software that fits your device.',
        h('select', { 'aria-label': 'Button at the top', onchange: (e) => attempt(async () => { if (e.target.value === 'pick') await pickProgram(); else config = await call('config', { software: e.target.value }) }).then(() => { showOpen(); showSettings() }) },
          [['', bestFit() ? `Automatic (${bestFit().name})` : 'Automatic'], ...openable().map((p) => [p.id, p.name]), ['pick', 'Another program']].map(([id, name]) => h('option', { value: id, selected: id === config.software }, name)))),
      row('Easter eggs', 'Small surprises that show up now and then.', toggle('Easter eggs', config.easter_eggs, async (on) => (config = await call('config', { easter_eggs: on })).easter_eggs))),
    card('update', 'Updates',
      row(update ? `Version ${update.version} is available` : `Version ${version}`,
        update ? `You have ${version}. Synesthesia closes for a moment and opens again. Your sounds and settings stay.` : !canUpdate ? 'This copy doesn’t know yet where new versions are published.' : checked ? 'This is the newest version.' : null,
        update ? h('span', { className: 'both' }, h('button', { className: 'plain', onclick: showNews }, 'What’s new'), updateButton('Update')) : h('button', { onclick: (e) => checkUpdate(e.target) }, 'Check for updates')),
      row('Check for updates when Synesthesia opens', 'Shows what is new if there is a newer version. Nothing is installed until you press Update now.', toggle('Check for updates when Synesthesia opens', config.check_updates, async (on) => (config = await call('config', { check_updates: on })).check_updates))),
    card('info', 'How Synesthesia works',
      h('p', {}, 'Synesthesia downloads only the sound of a video, straight from YouTube. It needs no other downloader. You can also import sounds from this PC, or drop them on the window.'),
      ...(lite() ? [
        h('p', {}, 'Every sound is a normal sound file in your sounds folder, so any other program can use it. The original is kept, so you can trim it again or undo an effect later.'),
        h('p', { className: 'soft' }, 'If YouTube changes something and downloads stop working, Synesthesia needs an update.')] : [
      h('p', {}, 'It finds the devices you have by itself: everything in the Stream Deck app, a GoXLR with the GoXLR Utility running, and MIDI pads. For anything else, let the device’s own software send a keyboard shortcut and choose that here.'),
      h('p', {}, 'Click a key with a sound to edit it, also one you made in the Stream Deck app. Drag a key to move it, or drag one of your sounds onto a free key. A sound can be on as many keys as you like, each with its own edits.'),
      h('p', {}, 'Your Stream Deck shows the page with the new key for a moment while it is added, then goes back to where you were. Keys you already have are never replaced.'),
      h('p', {}, 'When a page is full, Synesthesia makes a new one after it, with arrows back and forth and the page number. If there is no free key for the arrow, one of your sounds moves to the new page. You see which one before you add.'),
      h('p', { className: 'soft' }, `Keys on a Stream Deck or GoXLR keep working when Synesthesia is closed. If YouTube changes something and downloads stop working, Synesthesia needs an update.`)])),
    canContact && card('bug', 'Found a bug?',
      row('Both open GitHub in your browser. You need a free account there to report a bug.', null, h('span', { className: 'both' },
        canUpdate && h('button', { onclick: () => attempt(() => call('report')) }, icon('bug', 16), 'Report a bug'),
        h('button', { onclick: () => attempt(() => call('contact')) }, icon('link', 16), 'Contact the developer'))))))
}

// ---- updates ----
let checked = false // looked since the window opened, and found nothing newer
let fetching = '' // what the update buttons say while an update is on its way
const updateButtons = () => document.querySelectorAll('.getupdate')
function sayUpdate(text) {
  fetching = text
  for (const b of updateButtons()) { b.disabled = !!text; b.textContent = text || b.dataset.text }
  if ($('later-update')) $('later-update').disabled = !!text
}
let putOff = {} // the version the person wants to hear about later, and until when it stays quiet
let soon = 0
function showUpdate() {
  checked = !update
  if (!$('settings').hidden && !catching) showSettings()
  offerUpdate()
}
/** Shows a newer version, as soon as the person isn't in the middle of something. */
function offerUpdate() {
  clearTimeout(soon)
  if (!update || $('news').open || (putOff.version === update.version && Date.now() < putOff.until)) return
  if (!config || document.querySelector('dialog[open]') || jobs.length || catching || drag) soon = setTimeout(offerUpdate, 1000)
  else showNews()
}
/** The pop-out with what is new. */
function showNews() {
  const box = $('news'), later = h('button', { id: 'later-update', disabled: !!fetching, onclick: () => box.close() }, 'Later')
  box.replaceChildren(h('h2', { id: 'news-title' }, `Synesthesia ${update.version} is here`),
    h('p', { className: 'soft' }, `You have ${version}. To update, Synesthesia closes for a moment and opens again. Your sounds and settings stay.`),
    update.notes ? h('section', { className: 'notes', tabIndex: 0, 'aria-label': 'What’s new' }, notes(update.notes)) : '',
    h('div', {}, later, updateButton('Update now')))
  box.oncancel = (e) => { if (fetching) e.preventDefault() }
  // Quiet until Synesthesia is started again. If it keeps running next to the clock, for a day.
  box.onclose = () => { putOff = { version: update?.version, until: Date.now() + 864e5 } }
  box.showModal(); box.focus() // no button is chosen beforehand, because somebody may be typing
}
const updateButton = (text) => { const b = h('button', { className: 'main getupdate', disabled: !!fetching, onclick: getUpdate }, fetching || text); b.dataset.text = text; return b }
/** The little Markdown that patch notes use, as elements. Anything else stays text. */
function notes(text) {
  const inline = (line) => line.replace(/\[([^\]]+)\]\([^)]*\)/g, '$1').split(/(\*\*.+?\*\*|`.+?`)/).filter(Boolean)
    .map((t) => (/^\*\*.+\*\*$/.test(t) ? h('b', {}, t.slice(2, -2)) : /^`.+`$/.test(t) ? h('code', {}, t.slice(1, -1)) : t))
  const out = []
  for (const line of text.split('\n').map((l) => l.trim())) {
    const item = line.match(/^[-*] +(.*)/), title = line.match(/^#+ +(.*)/), last = out.at(-1)
    if (item) { const li = h('li', {}, inline(item[1])); last?.tagName === 'UL' ? last.append(li) : out.push(h('ul', {}, li)) }
    else if (line) out.push(h(title ? 'h3' : 'p', {}, inline(title ? title[1] : line)))
  }
  return out
}
async function checkUpdate(button) {
  button.disabled = true; button.textContent = 'Checking'
  await attempt(async () => {
    update = await call('check_update'); putOff = {}
    showUpdate()
    if (!update) note('You have the newest version.')
  })
  button.disabled = false; button.textContent = 'Check for updates'
}
async function getUpdate() {
  if (jobs.length) return note('Wait until your downloads are done, because Synesthesia closes to update.')
  sayUpdate('Downloading')
  const ok = await attempt(async () => { await call('update'); return true })
  if (!ok) return sayUpdate('')
  sayUpdate('Restarting')
  setTimeout(() => sayUpdate(''), 20000) // it should be gone by then
}

// ---- installing ----
/** Nothing is installed before one of the two versions is chosen. */
function install() {
  const box = $('ask')
  const choice = (to, name, text) => h('button', { onclick: () => attempt(async () => {
    const all = box.querySelectorAll('button')
    all.forEach((b) => (b.disabled = true))
    try { await installAs(to); box.close() } finally { all.forEach((b) => (b.disabled = false)) }
  }) }, h('b', {}, name), h('small', {}, text))
  box.replaceChildren(h('h2', {}, 'Which version do you want to install?'),
    h('p', { className: 'soft' }, 'You can switch later in Settings.'),
    h('div', { className: 'choices' },
      choice(false, 'Full', 'Downloads and edits sounds, and puts them on a Stream Deck, GoXLR, keyboard, MIDI pad or virtual soundboard.'),
      choice(true, 'Lite', 'Only downloads and edits sounds. It leaves devices and soundboards alone.')),
    h('div', {}, h('button', { className: 'plain', onclick: () => box.close() }, 'Not now')))
  box.showModal()
  document.activeElement.blur() // neither of the two is chosen beforehand
}
async function installAs(to) {
  setup = await call('install', { lite: to })
  $('banner').hidden = true
  await changeEdition(to)
  note('Synesthesia is installed. Next time, open it from the Start menu or the desktop.')
}
$('install').onclick = install
$('later').onclick = () => ($('banner').hidden = true)

// ---- tabs ----
function view(name) {
  catching?.stop()
  for (const b of document.querySelectorAll('.tab')) b.dataset.view === name ? b.setAttribute('aria-current', 'page') : b.removeAttribute('aria-current')
  $('sounds').hidden = name !== 'sounds'; $('settings').hidden = name !== 'settings'
  if (name === 'settings') { showSettings(); loadState().then(() => $('settings').hidden || catching || showSettings()) } // something may have been plugged in since
}
for (const b of document.querySelectorAll('.tab')) b.onclick = () => view(b.dataset.view)
for (const b of document.querySelectorAll('[data-icon]')) b.prepend(icon(b.dataset.icon))
$('searchbox').prepend(icon('search', 16))
$('brand').prepend(mark(30))

addEventListener('focus', () => config && loadDeck()) // keys may have been changed in Stream Deck meanwhile
document.addEventListener('contextmenu', (e) => { if (!e.target.matches('input[type=text]')) e.preventDefault() })

attempt(async () => {
  await loadState()
  showChecks(); $('go').replaceChildren(icon('update'), 'Download')
  if (update) showUpdate()
  $('banner').hidden = setup.here || setup.start_menu
  showEdition(); view('sounds'); showDeck(); showGrid(); $('link').focus()
  // The first time, this window is the installer.
  if (!$('banner').hidden && config.lite === null) install()
  const link = await call('link_first')
  if (link) gotLink(link)
  await loadDeck()
})
