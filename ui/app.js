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
    if (name === 'updating') sayUpdate(`Downloading ${Math.round(data * 100)}%`)
  },
}
function call(cmd, args = {}) {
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
function note(text, bad = false) {
  $('note').textContent = text
  $('note').className = bad ? 'note bad' : 'note'
  $('note').hidden = false
  // Shown again, so it is in front of a dialog that was opened in the meantime.
  if ($('note').matches(':popover-open')) $('note').hidePopover()
  $('note').showPopover()
  clearTimeout(noteTimer)
  noteTimer = setTimeout(() => ($('note').hidden = true), Math.max(3500, text.length * 70))
}
/** Runs something that may fail, and says so if it does. */
async function attempt(work) { try { return await work() } catch (e) { note(e.message, true) } }

function slider(value, label, change, done) {
  const shown = h('b')
  const input = h('input', { type: 'range', min: 0, max: 100, step: 1, value, 'aria-label': label })
  const show = () => { shown.textContent = input.value + '%'; input.style.setProperty('--p', input.value + '%') }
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
function showEdition() {
  document.body.classList.toggle('lite', lite())
  $('brand').lastChild.textContent = lite() ? 'Synesthesia Lite' : 'Synesthesia'
  $('add').querySelector('h2').textContent = lite() ? 'Paste a YouTube link to download its sound' : 'Paste a YouTube link to put its sound on a key'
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
/** Where a sound's key is right now, even if it was moved in Stream Deck. */
function placeOf(s) {
  for (const p of pages) { const k = s.key && p.keys.find((k) => k.id === s.key && k.sound); if (k) return `${p.name}, key ${keyNumber(p, [k.col, k.row])}` }
  return null
}

function showDeck() {
  if (lite()) {
    $('where').textContent = 'It is saved in your sounds folder. You can trim and change it any time.'
    $('go').disabled = false
    return $('go').replaceChildren(icon('update'), 'Download')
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
  $('go').disabled = plan?.kind === 'full' || !!b.missing
  $('go').replaceChildren(icon('plus'), own() ? (trigger ? `Add with ${trigger.label}` : 'Add without a shortcut') : plan?.kind === 'new_page' ? 'Add on a new page' : ok ? `Add to ${app() ? b.name : b.kind === 'goxlr' ? 'GoXLR' : 'Stream Deck'}` : 'Add sound')
  $('keys').style.gridTemplateColumns = p ? `repeat(${p.cols}, minmax(0, 1fr))` : '1fr'
  if (own()) return showOwn(b)
  if (app()) return showApp(b)
  if (!p) {
    $('keys').replaceChildren(h('div', { className: 'nodeck' }, icon('keys', 28), ok ? 'No pages were found.' : b.problem))
    $('where').textContent = ok ? '' : 'You can already add sounds, and put them on a key later.'
    return
  }
  $('where').textContent = explain(plan, p)
  const key = pages[plan.page] === p ? plan.key : null, turn = pages[plan.after] === p ? plan.arrow : null
  const cells = []
  for (let r = 0; r < p.rows; r++) for (let c = 0; c < p.cols; c++) {
    const k = p.keys.find((k) => k.col === c && k.row === r), turns = same([c, r], turn)
    const style = `--c:${COLORS[p.cols > 1 ? Math.round((c * 4) / (p.cols - 1)) : 2]}`
    if (k) cells.push(h('div', { className: `key${k.sound ? ' sound' : ''}${turns ? ' turn' : ''}`, style, title: turns ? `${k.label} moves to the new page` : k.label }, h('span', {}, k.label), turns && h('i', {}, 'Moves')))
    else {
      const on = same([c, r], key)
      cells.push(h('button', { type: 'button', className: turns ? 'key turn' : 'key', style, 'aria-pressed': String(!!on), 'aria-label': `Key ${keyNumber(p, [c, r])}, free${turns ? ', kept for the arrow to a new page' : ''}`, onclick: () => { picked = { page: p.id, key: [c, r] }; viewed = null; showDeck() } }, turns ? h('i', {}, icon('next', 14), 'Arrow') : on ? 'Next' : 'Free'))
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
      note(`${now ? pageName(now) : 'The new page'} is ready, and the next sound goes there.${r.warning ? ' ' + r.warning : ''}`, !!r.warning)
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
  const steps = [`Add a sound here. ${b.missing ? 'Your soundboard' : b.name} opens, and the sound is copied.`, 'Press the button to add a sound there.', 'In the window where you choose a file, press Ctrl+V and then Enter.']
  $('keys').replaceChildren(h('div', { className: 'own' }, ...(b.direct
    ? [h('p', {}, `New sounds show up in ${b.name} by themselves.`), h('p', { className: 'soft' }, `This needs the full version of ${b.name}. The trial doesn’t take sounds from other programs.`)]
    : [h('ol', {}, steps.map((s) => h('li', {}, s))), h('p', { className: 'soft' }, 'If you trim a sound later, add it there again.')]), choose))
  $('where').textContent = b.missing ? 'Choose your soundboard first.' : b.direct ? `The next sound goes into ${b.name}.` : `The next sound is copied, so you can paste it into ${b.name}.`
}

// ---- adding ----
async function add(trim) {
  const link = $('link').value.trim()
  if (!link) { note('Paste a YouTube link first.'); return $('link').focus() }
  const job = { id: crypto.randomUUID(), title: '', step: 'find', part: 0 }
  const to = goal(), name = board().name, paste = app() && !board().direct
  $('link').value = ''; picked = viewed = null
  if (!trim) trigger = chooser = null
  jobs.unshift(job); showGrid(); showDeck()
  try {
    const r = await call('add', { job: job.id, link, trim, goal: to })
    jobs = jobs.filter((j) => j !== job); sounds.unshift(r.sound)
    if (r.moved) await loadState() // the sound that moved has a new key
    showGrid()
    if (r.trim && !document.querySelector('dialog[open]')) { edit(r.sound, to.trigger); if (!trim) note('This video is long, so choose the part you want.') }
    else if (r.problem) note(`“${r.sound.name}” is saved, but not on a key yet. ${r.problem}`, true)
    await loadDeck()
    if (!r.trim && !r.problem) placed(r, name, paste)
  } catch (e) {
    jobs = jobs.filter((j) => j !== job); showGrid()
    if (e.message !== 'Cancelled') { note(e.message, true); if (!$('link').value) $('link').value = link }
  }
}
function placed({ sound, warning }, name, paste) {
  if (lite()) return note(`“${sound.name}” is saved in your sounds folder.`)
  if (paste) return note(`“${sound.name}” is copied. In ${name}, add a sound, then press Ctrl+V and Enter.`)
  if (sound.given === name) return note(`“${sound.name}” is in ${name}.`)
  const at = placeOf(sound), says = at ? `is on ${name}: ${at}` : sound.trigger ? `plays when you press ${sound.trigger.label}` : 'is in your sounds'
  note(`“${sound.name}” ${says}.${warning ? ' ' + warning : ''}`, !!warning)
}
function progress(p) {
  const job = jobs.find((j) => j.id === p.job)
  if (!job) return
  Object.assign(job, { title: p.title, step: p.step, part: p.part })
  const cell = document.querySelector(`[data-job="${job.id}"]`)
  if (cell) fillJob(cell, job)
}
const STEPS = { find: 'Looking up the video', download: 'Downloading', save: 'Saving' }
function fillJob(cell, job) {
  cell.querySelector('.name').textContent = job.title || 'YouTube link'
  cell.querySelector('.soft').textContent = STEPS[job.step] + (job.step === 'download' ? `, ${Math.round(job.part * 100)}%` : '')
  cell.querySelector('.bar i').style.width = job.part * 100 + '%'
}
$('add').onsubmit = (e) => { e.preventDefault(); add(false) }
$('trim').onclick = () => add(true)

// A link can also be pasted anywhere, or dragged in from the browser.
document.addEventListener('paste', (e) => {
  if (e.target.matches('input') || document.querySelector('dialog[open]')) return
  $('link').value = e.clipboardData.getData('text').trim(); view('sounds'); $('link').focus()
})
document.addEventListener('dragover', (e) => e.preventDefault())
document.addEventListener('drop', (e) => {
  e.preventDefault()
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
const hasEffects = (s) => EFFECTS.some((e) => s[e])
const madeUrl = (s) => (hasEffects(s) ? `/media/${s.id}.made?${[formatOf(s), s.start, s.end, s.normalize, ...EFFECTS.map((e) => s[e])].join('-')}` : null)
function playSound(s, { from = s.start, start = s.start, end = s.end, volume = s.volume, gain = s.gain, made = madeUrl(s), tick = () => {}, over = () => {} } = {}) {
  stopSound()
  const me = (playing = { id: s.id, start, end, tick, over, made })
  const url = made ?? `/media/${s.id}.m4a`, begin = made ? start : 0
  if (!audio.src.endsWith(url)) audio.src = url
  audio.volume = volume / 100
  setGain(gain)
  audio.currentTime = from - begin
  document.body.classList.add('playing')
  audio.play().catch((e) => { if (playing === me) { stopSound(); if (e.name !== 'AbortError') note('This sound can’t be played. Its original file may be missing.', true) } })
  let times = null, seen = from - 0.1, was = from
  findBooms(s).then((t) => (times = t))
  const step = () => {
    if (playing !== me) return
    const now = begin + audio.currentTime
    if (now < was || now - was > 0.5) seen = now - 0.1 // it skipped to somewhere else
    was = now
    if (times) { for (const t of times) if (t > seen && t <= now && now - t < 1.5) boom(); seen = Math.max(seen, now) }
    if (audio.ended || now >= me.end) return stopSound()
    me.tick(now)
    requestAnimationFrame(step)
  }
  requestAnimationFrame(step)
}

// ---- the library ----
function showGrid() {
  const query = $('search').value.trim().toLowerCase()
  const list = sounds.filter((s) => `${s.name} ${s.video_title} ${s.author}`.toLowerCase().includes(query))
  $('count').textContent = sounds.length ? (query ? `${list.length} of ${sounds.length}` : `${sounds.length} ${sounds.length === 1 ? 'sound' : 'sounds'}`) : ''
  $('searchbox').hidden = sounds.length < 2 && !query
  $('empty').textContent = sounds.length ? (list.length ? '' : `No sounds match “${$('search').value.trim()}”.`) : jobs.length ? '' : 'No sounds yet. Copy a link on YouTube, paste it above, and the sound shows up here' + (lite() ? '.' : ' and on your device.')
  $('empty').hidden = !$('empty').textContent
  const going = jobs.map((job) => {
    const cell = h('div', { className: 'cell', 'data-job': job.id },
      h('div', { className: 'pic' }, mark(64), h('div', { className: 'bar' }, h('i'))),
      h('div', { className: 'name' }), h('div', { className: 'soft' }),
      h('button', { className: 'bin', style: 'opacity:1', 'aria-label': 'Stop', title: 'Stop', onclick: () => call('stop', { id: job.id }) }, icon('close', 16)))
    fillJob(cell, job)
    return cell
  })
  $('grid').replaceChildren(...going, ...list.map(cell))
}
function cell(s) {
  const at = !lite() && [placeOf(s), s.given, s.trigger?.label].filter(Boolean).join(' · ')
  const img = h('img', { src: `/media/${s.id}.jpg`, alt: '', loading: 'lazy', onerror: () => img.remove() })
  const listen = h('button', { className: 'listen', 'aria-label': `Listen to ${s.name}`, title: 'Listen here' }, icon('play', 16))
  const show = (on) => { listen.classList.toggle('on', on); listen.replaceChildren(icon(on ? 'stop' : 'play', 16)) }
  show(playing?.id === s.id)
  if (playing?.id === s.id) playing.over = () => show(false)
  listen.onclick = () => { if (playing?.id === s.id) return stopSound(); playSound(s, { over: () => show(false) }); show(true) }
  return h('div', { className: 'cell', style: `--c:${colorOf(s)}` },
    h('button', { className: 'open', title: 'Trim or change', onclick: () => edit(s) },
      h('span', { className: 'pic' }, icon('note', 30), img, at && h('em', {}, at), h('b', {}, length(s.end - s.start))),
      h('span', { className: 'name' }, s.name),
      h('span', { className: 'soft name', style: 'font-weight:400' }, at || s.key || lite() ? s.author : 'Not on a key yet')),
    listen,
    h('button', { className: 'bin', 'aria-label': `Delete ${s.name}`, title: 'Delete', onclick: () => remove(s) }, icon('trash')))
}
$('search').oninput = showGrid
$('search').onkeydown = (e) => { if (e.key === 'Escape') { $('search').value = ''; showGrid() } }
$('folder').onclick = () => attempt(() => call('open_folder'))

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
const STILL = 900 // how many milliseconds a handle is held still before the waveform zooms in
let previews = 0 // every preview gets an address of its own, so an old one is never played
function edit(s, wanted = null) {
  stopSound()
  const box = $('editor'), total = s.seconds, least = Math.min(0.1, total)
  const on = Object.fromEntries(EFFECTS.map((e) => [e, !!s[e]]))
  let { start, end, volume, press, thumbnail, normalize } = s, head = start, keys = s.trigger ?? wanted
  const at = placeOf(s), plan = planned(), device = board(), to = { ...goal(), trigger: null }
  const deck = boards.some((b) => b.kind === 'streamdeck'), paste = app() && !device.direct
  const adds = !lite() && !own() && !device.missing && (!at || app()) // a soundboard can have it besides the key
  // Adding from here can make a new page as well, so it says so here too.
  const news = !at && plan?.kind === 'new_page' ? explain(plan, pages[plan.after]) : ''

  const name = h('input', { type: 'text', id: 'editor-title', value: s.name, maxLength: 60, 'aria-label': 'Name', spellcheck: false })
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
      if (past && held.get() === anchor.at) {
        view.from = Math.max(0, Math.min(total - view.width, view.from + Math.max(-1, Math.min(1, past * 8)) * view.width * (passed / 1000)))
        follow()
      }
    }
    if (held || view.width !== total) moving = requestAnimationFrame(frame)
  }
  // Zoomed in, the 400 bars of the whole sound are not enough.
  let detail = null, loading = null
  const loadDetail = () => (loading ??= call('waveform', { id: s.id }).then(() => fetch(`/media/${s.id}.waveform`)).then((r) => r.arrayBuffer()).then((b) => { if (b.byteLength) detail = new Uint8Array(b); if (box.open) draw() }).catch(() => {}))

  const setStart = (v) => { start = Math.max(0, Math.min(v, end - least)); head = start; moved() }
  const setEnd = (v) => { end = Math.min(total, Math.max(v, start + least)); moved() }
  const left = grip('Start', () => start, setStart), right = grip('End', () => end, setEnd)
  const wave = h('div', { className: 'wave', onclick: (e) => { head = Math.max(start, Math.min(where(e), end - 0.05)); play(true) } }, canvas, line, left, right)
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
    left.setAttribute('aria-valuenow', start.toFixed(2)); right.setAttribute('aria-valuenow', end.toFixed(2))
    from.value = fine(start); until.value = fine(end); long.textContent = length(end - start)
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
  let made = { key: '', url: null, pops: 0 }, making = Promise.resolve()
  /** What to play for this part: the original at another level, or a preview with the effects. */
  async function ready() {
    if (!hasEffects(on)) return { gain: await gainNow(), made: null }
    const want = { id: s.id, start, end, finish: { normalize, ...on } }, key = JSON.stringify(want)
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
    stopSound(); if (measuring % 2) measuring++
    ask = name === 'pops' && on.pops
    label()
    if (on[name]) { head = start; play() } // so you hear right away what it did
  } }, icon(name, 16), text))
  const label = (wait) => button.replaceChildren(icon(playing || wait ? 'stop' : 'play', 16), wait ? (on.nuke ? 'Nuking' : on.fry ? 'Frying' : on.low ? 'Ruining' : on.pops ? 'Cleaning' : 'Measuring') : playing ? 'Stop' : 'Listen')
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
    playSound(s, { ...sound, from: head, start, end, volume, tick: (t) => { head = Math.max(start, t); put(line, head) }, over: () => { if (head >= end - 0.1) head = start; put(line, head); label() } })
    label()
  }

  let busy = false
  const buttons = []
  async function work(job) {
    if (busy) return
    busy = true; stopSound(); buttons.forEach((b) => (b.disabled = true))
    try { await job() } catch (e) { note(e.message, true) } finally { busy = false; buttons.forEach((b) => (b.disabled = false)) }
  }
  const save = async () => {
    const r = await call('edit', { id: s.id, name: name.value, start, end, volume, press, thumbnail, finish: { normalize, ...on }, format: format.value, trigger: keys })
    swap(r.sound)
    if (r.problem) note(`Saved, but not everything could be changed. ${r.problem}`, true)
    return r
  }
  const finish = async (text) => { box.close(); showGrid(); await loadDeck(); if (text) note(text) }
  const act = (cls, ico, text, job) => { const b = h('button', { className: cls, onclick: () => work(job) }, ico && icon(ico), text); buttons.push(b); return b }
  const noSilence = act('', 'silence', 'Remove silence', async () => {
    const [a, b] = await call('silence', { id: s.id, start, end }), less = a - start + end - b
    if (less < 0.01) return note('There is no silence at the start or end.')
    setEnd(b); setStart(a)
    note(`Removed ${less.toFixed(less < 0.1 ? 2 : 1)} s of silence.`)
  })
  noSilence.title = 'Moves the handles to where the sound starts and ends'
  const format = h('select', { 'aria-label': 'File format' }, formatOptions(formatOf(s)))
  // Discord takes 5.2 seconds and 512 KB, as MP3 or OGG. A WAV of five seconds is already too big.
  const forDiscord = h('button', { title: 'At most 5 seconds, as an MP3', onclick: () => {
    const cut = end - start > 5.005, mp3 = format.value === 'mp3'
    if (!cut && mp3) return note('This already fits Discord’s soundboard.')
    if (cut) { stopSound(); setEnd(start + 5) }
    format.value = 'mp3'
    note(cut ? 'Cut to 5 seconds from the start handle, as an MP3. Press Save to keep it.' : 'The length already fits. It is saved as an MP3 now, which Discord takes. Press Save to keep it.')
  } }, icon('cut', 16), 'Trim for Discord soundboard')

  box.replaceChildren(
    h('div', { className: 'title' }, name, h('button', { className: 'plain', title: 'Open the video on YouTube', onclick: () => call('open_video', { id: s.id }) }, icon('link', 16), 'YouTube'),
      h('button', { className: 'plain square', 'aria-label': 'Close', title: 'Close', onclick: () => box.close() }, icon('close'))),
    wave,
    h('div', { className: 'transport' }, button, long, here('Start here', setStart), here('End here', setEnd), h('label', {}, 'From', from), h('label', {}, 'to', until)),
    h('div', { className: 'effects cuts' }, noSilence, forDiscord, h('span', { className: 'grow' }), h('label', {}, 'File format', format)),
    h('div', { className: 'effects' },
      effect('pops', 'Remove pops', 'Takes out clicks and pops'),
      effect('fry', 'Deep fry', 'Far too much bass, distortion and crunch, like the memes'),
      effect('nuke', 'Nuke it', 'Deep fry, but much harsher'),
      effect('low', 'Extreme low quality', 'Like a tiny MP3 over an old phone')),
    lite() ? '' : h('div', { className: 'pair' },
      h('label', {}, h('span', {}, 'Volume'), slider(volume, 'Volume', (v) => { volume = v; if (playing) audio.volume = v / 100 })),
      h('label', {}, h('span', {}, 'When you press the key'), pressSelect(press, (v) => (press = v)))),
    h('div', { className: 'pair low' },
      !lite() && h('div', {}, h('span', {}, 'Shortcut or pad'), catcher(keys, s.id, (t) => (keys = t))),
      h('div', { className: 'checks' },
        deck && h('label', { className: 'check', title: 'Shows the video’s thumbnail as the picture of its Stream Deck key' }, h('input', { type: 'checkbox', checked: thumbnail, onchange: (e) => (thumbnail = e.target.checked) }), 'Thumbnail on the key'),
        h('label', { className: 'check', title: 'Makes the sound about as loud as other sounds' }, h('input', { type: 'checkbox', checked: normalize, onchange: (e) => { normalize = e.target.checked; stopSound() } }), 'Normalize sound level'))),
    h('div', { className: 'foot' },
      at ? act('', null, 'Take off the key', async () => { swap(await call('take_off', { id: s.id })); await finish(`The key is free again. “${s.name}” is kept here.`) }) : null,
      h('span', { className: 'grow soft' }, at ?? news),
      act(adds ? '' : 'main', null, 'Save', async () => { const r = await save(); await finish(r.problem ? '' : 'Saved') }),
      !adds ? null : act('main', 'plus', `Add to ${device.name}`, async () => {
        await save()
        const done = await call('put', { id: s.id, goal: to }); swap(done.sound); picked = viewed = null
        if (done.moved) await loadState()
        await finish(); placed(done, device.name, paste)
      })))
  box.onclose = () => { stopSound(); held = null; call('forget').catch(() => {}); catching?.stop(); removeEventListener('resize', draw) }
  box.oncancel = (e) => { if (busy) e.preventDefault() }
  box.onkeydown = (e) => { if (e.key === ' ' && !e.target.matches('input, button, select')) { e.preventDefault(); play() } }
  addEventListener('resize', draw)
  label(); box.showModal(); moved(); button.focus()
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
        update ? h('span', { className: 'both' }, h('button', { className: 'plain', onclick: () => call('whats_new') }, 'What’s new'), h('button', { className: 'main getupdate', disabled: !!fetching, onclick: getUpdate }, fetching || 'Update')) : h('button', { onclick: (e) => checkUpdate(e.target) }, 'Check for updates')),
      row('Check for updates by itself', 'Once a day while it is open. Nothing is installed until you press Update.', toggle('Check for updates by itself', config.check_updates, async (on) => (config = await call('config', { check_updates: on })).check_updates))),
    card('info', 'How Synesthesia works',
      h('p', {}, 'Synesthesia downloads only the sound of a video, straight from YouTube. It needs no other downloader.'),
      ...(lite() ? [
        h('p', {}, 'Every sound is a normal sound file in your sounds folder, so any other program can use it. The original is kept, so you can trim it again or undo an effect later.'),
        h('p', { className: 'soft' }, 'If YouTube changes something and downloads stop working, Synesthesia needs an update.')] : [
      h('p', {}, 'It finds the devices you have by itself: everything in the Stream Deck app, a GoXLR with the GoXLR Utility running, and MIDI pads. For anything else, let the device’s own software send a keyboard shortcut and choose that here.'),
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
function sayUpdate(text) { fetching = text; for (const b of updateButtons()) { b.disabled = !!text; b.textContent = text || 'Update' } }
let putOff = '' // a version the person wants to hear about later
function showUpdate() {
  checked = !update
  $('news').hidden = !update || putOff === update.version
  if (update) $('newstext').textContent = `Synesthesia ${update.version} is available. You have ${version}.`
  if (!$('settings').hidden) showSettings()
}
async function checkUpdate(button) {
  button.disabled = true; button.textContent = 'Checking'
  await attempt(async () => {
    update = await call('check_update'); putOff = ''
    showUpdate()
    note(update ? `Synesthesia ${update.version} is available.` : 'You have the newest version.')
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
$('update').onclick = getUpdate
$('notnow').onclick = () => { putOff = update.version; showUpdate() }
$('whatsnew').onclick = () => attempt(() => call('whats_new'))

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
  $('thumbnail').checked = config.thumbnail; $('normalize').checked = config.normalize; $('format').replaceChildren(...formatOptions(config.format))
  if (update) showUpdate()
  $('banner').hidden = setup.here || setup.start_menu
  showEdition(); view('sounds'); showDeck(); showGrid(); $('link').focus()
  // The first time, this window is the installer.
  if (!$('banner').hidden && config.lite === null) install()
  const link = await call('link_first')
  if (link) gotLink(link)
  await loadDeck()
})
