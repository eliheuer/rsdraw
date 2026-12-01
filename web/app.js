import { Display } from './display.js';

const board = document.querySelector('#board');
const entry = document.querySelector('#text-entry');
const loader = document.querySelector('#loader');
const fileInput = document.querySelector('#open-file');
const notice = document.querySelector('#notice');
let noticeTimer;

function message(text) {
  notice.textContent = text;
  notice.hidden = false;
  clearTimeout(noticeTimer);
  noticeTimer = setTimeout(() => { notice.hidden = true; }, 5000);
}

function fail(error) {
  console.error(error);
  loader.hidden = false;
  loader.textContent = 'The editor could not be displayed. ' + (error?.message || error);
}

function download(name, bytes, type) {
  const url = URL.createObjectURL(new Blob([bytes], { type }));
  const link = Object.assign(document.createElement('a'), { href: url, download: name });
  document.body.append(link);
  link.click();
  link.remove();
  setTimeout(() => URL.revokeObjectURL(url), 60000);
}

async function start() {
  const { default: init, WebApp, GpuPresenter } = await import('./pkg/rsdraw_web.js');
  await init();
  const app = new WebApp();
  let frame = 0, lastTick = 0, repaint = true, stopped = false;
  let filename = 'drawing.rsdraw', editing = false, dirty = false, composing = false;
  let documentGeneration = 0, openSequence = 0;
  const beforeUnload = event => { event.preventDefault(); event.returnValue = ''; };
  const display = new Display(board, app, GpuPresenter, schedule, error => { stopped = true; fail(error); });

  function schedule(paint = true) {
    repaint ||= paint;
    if (!frame && !stopped) frame = requestAnimationFrame(draw);
  }

  function draw(now) {
    frame = 0;
    if (display.switching || !display.backend || stopped) return;
    const animating = app.needsAnimation();
    if (animating) repaint = app.tick(lastTick ? Math.min((now - lastTick) / 1000, 0.25) : 0) || repaint;
    lastTick = animating ? now : 0;
    if (repaint) {
      repaint = false;
      display.paint();
      if (!stopped && !display.switching) loader.hidden = true;
    }
    if (animating) schedule(false);
  }

  function sync(paint = true) {
    const theme = app.isDark() ? 'dark' : 'light';
    if (document.documentElement.dataset.theme !== theme) {
      document.documentElement.dataset.theme = theme;
      document.querySelector('meta[name="theme-color"]').content =
        getComputedStyle(document.documentElement).getPropertyValue('--panel').trim();
    }
    const nextEditing = app.isEditing();
    if (editing !== nextEditing) {
      editing = nextEditing;
      if (editing) entry.focus({ preventScroll: true });
      else if (document.activeElement === entry) board.focus({ preventScroll: true });
    }
    const nextDirty = app.isDirty();
    if (dirty !== nextDirty) {
      dirty = nextDirty;
      if (dirty) window.addEventListener('beforeunload', beforeUnload);
      else window.removeEventListener('beforeunload', beforeUnload);
    }
    const title = app.title();
    if (title !== document.title) {
      document.title = title;
      document.querySelector('#file-name').textContent = title.replace(/ - rsdraw$/, '');
    }
    board.style.cursor = app.cursor();
    if (paint || app.needsAnimation()) schedule(paint);
  }

  function canReplace() {
    return !app.isDirty() || confirm('Discard the current unsaved changes?');
  }

  async function readFile(file) {
    if (!file) return;
    const sequence = ++openSequence;
    const generation = documentGeneration;
    try {
      const json = await file.text();
      if (sequence !== openSequence || generation !== documentGeneration) return;
      if (canReplace()) {
        app.loadDocument(json, file.name);
        documentGeneration++;
        filename = file.name;
      }
    } catch (error) {
      message('Could not open drawing. ' + (error?.message || error));
    }
    sync();
  }

  async function handleRequest(action) {
    switch (action) {
      case 'new':
        if (canReplace()) {
          app.newDocument();
          documentGeneration++;
          filename = 'drawing.rsdraw';
        }
        break;
      case 'open':
        fileInput.value = '';
        fileInput.click();
        break;
      case 'save':
      case 'saveAs': {
        let name = action === 'saveAs' ? prompt('Save drawing as', filename) : filename;
        if (!name?.trim()) break;
        name = name.trim().replace(/\.rsdraw$/i, '') + '.rsdraw';
        download(name, app.documentJson(), 'application/json');
        filename = name;
        app.markSaved(name);
        break;
      }
      case 'export': {
        const png = app.exportPng();
        if (png.length) download(filename.replace(/\.[^.]+$/, '') + '.png', png, 'image/png');
        else message('Add a shape before exporting a PNG.');
        break;
      }
      case 'copy':
        try { await navigator.clipboard.writeText(app.clipboardText()); }
        catch { message('Copied within rsdraw. Use the keyboard shortcut to copy to another app.'); }
        break;
      case 'paste': {
        const generation = documentGeneration;
        try {
          const text = await navigator.clipboard.readText();
          if (generation === documentGeneration) app.pasteText(text);
        }
        catch {
          if (generation !== documentGeneration) break;
          const internal = app.clipboardText();
          if (internal) app.pasteText(internal);
          else message('Use the keyboard paste shortcut to paste from the clipboard.');
        }
        break;
      }
    }
    sync();
  }

  function afterInput(paint = true) {
    const action = app.takeRequest();
    if (action) handleRequest(action).catch(error => message(String(error)));
    sync(paint);
  }

  const mask = event => Number(event.shiftKey) | (Number(event.altKey) << 1)
    | (Number(event.ctrlKey || event.metaKey) << 2);
  function position(e) {
    const rect = board.getBoundingClientRect();
    return [(e.clientX - rect.left) / display.uiScale, (e.clientY - rect.top) / display.uiScale];
  }

  // Two touch contacts control the camera. Single contacts use the active tool.
  const contacts = new Map();
  let active = null, multi = false, lastTap;
  function pair() {
    const [[x, y], [u, v]] = [...contacts.values()];
    return [(x + u) / 2, (y + v) / 2, Math.hypot(x - u, y - v)];
  }
  board.addEventListener('pointerdown', e => {
    if (e.target === entry || loader.hidden === false) return;
    e.preventDefault();
    if (!editing) board.focus({ preventScroll: true });
    const p = position(e);
    board.setPointerCapture(e.pointerId);
    if (e.pointerType === 'touch') contacts.set(e.pointerId, p);
    if (contacts.size > 1) {
      if (!multi) app.pointerCancel();
      multi = true; active = null; lastTap = null;
    } else if (active === null && !multi) {
      active = e.pointerId;
      const repeat = lastTap && e.timeStamp - lastTap.time < 450 && e.button === lastTap.button
        && Math.hypot(p[0] - lastTap.x, p[1] - lastTap.y) < 5;
      const count = repeat ? Math.min(lastTap.count + 1, 3) : 1;
      lastTap = { time: e.timeStamp, x: p[0], y: p[1], button: e.button, count };
      app.pointerDown(...p, e.button, mask(e), count);
    }
    afterInput();
  });

  board.addEventListener('pointermove', e => {
    let paint = false;
    if (multi) {
      if (contacts.size !== 2 || !contacts.has(e.pointerId)) return;
      const [x, y, previousDistance] = pair();
      contacts.set(e.pointerId, position(e));
      const [nx, ny, distance] = pair();
      app.wheel(x, y, nx - x, ny - y, 0);
      if (previousDistance && distance) app.pinch(nx, ny, distance / previousDistance);
      paint = true;
    } else if (active === null || active === e.pointerId) {
      if (contacts.has(e.pointerId)) contacts.set(e.pointerId, position(e));
      const points = active === null ? [] : (e.getCoalescedEvents?.() || []);
      for (const point of points.length ? points : [e]) {
        paint = app.pointerMove(...position(point), mask(e)) || paint;
      }
    }
    afterInput(paint);
  });

  function endPointer(e, cancelled) {
    if (e.pointerId === active) {
      if (cancelled) app.pointerCancel();
      else app.pointerUp(...position(e), e.button, mask(e));
      active = null;
    }
    contacts.delete(e.pointerId);
    if (!contacts.size) multi = false;
    afterInput();
  }
  board.addEventListener('pointerup', e => endPointer(e, false));
  for (const event of ['pointercancel', 'lostpointercapture']) {
    board.addEventListener(event, e => {
      if (e.pointerId === active || contacts.has(e.pointerId)) endPointer(e, true);
    });
  }
  board.addEventListener('pointerleave', () => {
    if (active === null && !multi) { app.pointerLeave(); afterInput(); }
  });
  board.addEventListener('contextmenu', e => e.preventDefault());
  board.addEventListener('wheel', e => {
    e.preventDefault();
    const factor = (e.deltaMode === 1 ? 16 : e.deltaMode === 2 ? board.clientHeight : 1) / display.uiScale;
    app.wheel(...position(e), -e.deltaX * factor, -e.deltaY * factor, mask(e));
    afterInput();
  }, { passive: false });

  board.addEventListener('keydown', e => {
    if (e.isComposing || composing || e.key === 'Tab' && !editing) return;
    if ((e.metaKey || e.ctrlKey) && ['c', 'x', 'v'].includes(e.key.toLowerCase())) return;
    if (editing && !e.metaKey && !e.ctrlKey && [...e.key].length === 1) return;
    if (app.keyDown(e.key, mask(e))) { e.preventDefault(); afterInput(); }
  });
  board.addEventListener('keyup', e => { app.keyUp(e.key, mask(e)); });
  window.addEventListener('blur', () => {
    app.keyUp(' ', 0);
    if (active !== null || multi) app.pointerCancel();
    active = null; multi = false; contacts.clear();
    afterInput();
  });
  for (const [event, key] of [['copy', 'c'], ['cut', 'x']]) {
    board.addEventListener(event, e => {
      app.keyDown(key, 4);
      if (app.takeRequest() === 'copy') {
        e.clipboardData.setData('text/plain', app.clipboardText());
        e.preventDefault();
      }
      sync();
    });
  }
  board.addEventListener('paste', e => {
    e.preventDefault();
    app.pasteText(e.clipboardData.getData('text/plain'));
    sync();
  });
  function insert() {
    if (composing || !entry.value) return;
    app.insertText(entry.value);
    entry.value = '';
    sync();
  }
  entry.addEventListener('input', insert);
  entry.addEventListener('compositionstart', () => { composing = true; });
  entry.addEventListener('compositionend', () => { composing = false; queueMicrotask(insert); });
  entry.addEventListener('beforeinput', e => {
    if (composing || !e.cancelable) return;
    const key = { deleteContentBackward: 'Backspace', deleteContentForward: 'Delete',
      insertLineBreak: 'Enter', insertParagraph: 'Enter' }[e.inputType];
    if (key && app.keyDown(key, 0)) { e.preventDefault(); afterInput(); }
  });

  fileInput.addEventListener('change', () => readFile(fileInput.files[0]));
  board.addEventListener('dragover', e => { if (e.dataTransfer.types.includes('Files')) e.preventDefault(); });
  board.addEventListener('drop', e => { e.preventDefault(); readFile(e.dataTransfer.files[0]); });
  const resize = () => { display.resize(); schedule(); };
  new ResizeObserver(resize).observe(board);
  function watchPixelRatio() {
    matchMedia('(resolution: ' + devicePixelRatio + 'dppx)').addEventListener('change', () => {
      resize(); watchPixelRatio();
    }, { once: true });
  }
  watchPixelRatio();
  const choice = new URLSearchParams(location.search).get('renderer') || 'auto';
  await display.open(choice === 'auto' ? 'webgpu' : choice);
  board.focus({ preventScroll: true });
  sync();
}

start().catch(fail);
