// Runs in our own page, never in a mail: each mail sits in a frame that may not run scripts.
const made = new Map();
let shown = null, wanted = null;

// Pictures that nobody can see only tell the sender that the mail was opened. From Edison's `body-remove-trackers.es6`.
const HIDDEN = /[^-](?:max-)?(?:width|height)\s*[=:]\s*['"]?(?:0*[123]\D|0+\D)|display\s*:['"]?\s*none|visibility\s*:['"]?\s*hidden/i;
const DOCTYPE = '<!doctype html>';
const NO_FETCH = '<meta http-equiv="Content-Security-Policy" content="img-src data:">';

function framed() {
  const frame = document.createElement('iframe');
  // Scripts in a mail never run. A click on a link goes to the program, which gives it to the browser.
  frame.sandbox = 'allow-same-origin allow-top-navigation-by-user-activation';
  return frame;
}

function fit(frame) {
  frame.style.height = frame.contentDocument.documentElement.scrollHeight + 'px';
}

function links(frame) {
  for (const link of frame.contentDocument.querySelectorAll('[href]')) link.target = '_top';
}

function prepare(id, head, body, pictures) {
  if (made.has(id)) return;
  const page = document.createElement('section');
  page.className = 'waiting';
  page.innerHTML = head;
  page.body = pictures && /<img|background\s*=|url\(/i.test(body) ? body : null;
  const frame = framed();
  frame.onload = () => {
    fit(frame);
    links(frame);
    page.ready = true;
    if (wanted === id) swap(id);
  };
  frame.srcdoc = body.replace(DOCTYPE, DOCTYPE + NO_FETCH);
  page.querySelector('main').append(frame);
  document.body.append(page);
  made.set(id, page);
  for (const [old, node] of made) {
    if (made.size <= 6) break;
    if (node !== shown && old !== id && old !== wanted) { node.remove(); made.delete(old); }
  }
}

// Only a mail that is on the screen fetches its pictures, because that tells the sender that it was opened. The text is there first, and a
// second frame with the pictures takes the place of the first before the next picture of the screen.
function fetchPictures(id) {
  const page = made.get(id), body = page.body;
  if (!body) return;
  page.body = null;
  const old = page.querySelector('iframe'), frame = framed();
  old.after(frame);
  const inside = frame.contentDocument;
  inside.open();
  inside.write(body.replace(/<\s*img[^>]+>/gi, (tag) => (HIDDEN.test(tag) ? '' : tag)).replace(/(["'(=]\s*)cid:/gi, `$1cid:${id}/`));
  inside.close();
  fit(frame);
  links(frame);
  old.remove();
  let seen = '';
  // Counted, so that a mail as high as its frame cannot make itself higher for ever.
  new ResizeObserver(() => {
    const now = [...inside.images].filter((one) => one.complete).length + ' ' + frame.clientWidth;
    if (now !== seen) { seen = now; fit(frame); }
  }).observe(inside.documentElement);
  frame.onload = () => fit(frame);
}

function show(id) {
  wanted = id;
  if (made.get(id).ready) swap(id);
}

function hide() {
  if (shown) shown.className = 'waiting';
  shown = wanted = null;
}

function swap(id) {
  if (shown) shown.className = 'waiting';
  shown = made.get(id);
  shown.className = '';
  scrollTo(0, 0);
  requestAnimationFrame(() => requestAnimationFrame(() => {
    tell(id);
    if (shown === made.get(id)) fetchPictures(id);
  }));
}

const tell = (id) => webkit.messageHandlers.mail.postMessage(id);
tell(-1); // ready for the first mail
