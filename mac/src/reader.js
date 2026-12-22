// Runs in our own page, never in a mail: each mail sits in a frame that may not run scripts.
const made = new Map();
let shown = null, wanted = null;

function prepare(id, head, body) {
  if (made.has(id)) return;
  const page = document.createElement('section');
  page.className = 'waiting';
  page.innerHTML = head;
  const frame = document.createElement('iframe');
  frame.sandbox = 'allow-same-origin';
  frame.onload = () => {
    frame.style.height = frame.contentDocument.documentElement.scrollHeight + 'px';
    page.ready = true;
    if (wanted === id) swap(id);
  };
  frame.srcdoc = body;
  page.querySelector('main').append(frame);
  document.body.append(page);
  made.set(id, page);
  for (const [old, node] of made) {
    if (made.size <= 6) break;
    if (node !== shown && old !== id && old !== wanted) { node.remove(); made.delete(old); }
  }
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
  requestAnimationFrame(() => requestAnimationFrame(() => tell(id)));
}

const tell = (id) => webkit.messageHandlers.mail.postMessage(id);
tell(-1); // ready for the first mail
