// Tries mac/src/visit.js on invented pages, each made like one that senders use, in the engine of Safari. Nothing is fetched.
// usage: PLAYWRIGHT=<folder of playwright-core> node tools/visit/check.cjs
const { webkit } = require(process.env.PLAYWRIGHT || 'playwright-core');
const script = require('fs').readFileSync(require('path').join(__dirname, '../../mac/src/visit.js'), 'utf8').replace(/^(\/\/.*\n)+/, '');
const done = '<h1>All set</h1><p>You have been unsubscribed.</p>', form = (inside, more = '') => `<form method=post action=/done ${more}>${inside}</form>`;
// Each page, and what has to come of it: "left", or "stuck" where it is the person's to go on. `gone` says what the sender has to have received.
const pages = {
  'left at once': [done, 'left'],
  'one button': [`<p>If you unsubscribe, you will no longer receive our news.</p>${form('<button>Unsubscribe</button>')}`, 'left'],
  'a question first': [`<h2>Are you sure you want to unsubscribe?</h2>${form('<button name=a value=no>No, keep me subscribed</button><button name=a value=yes>Yes, unsubscribe me</button>')}`, 'left', 'a=yes'],
  'subscribe beside it': [`${form('<button name=a value=stay>Stay subscribed</button> <button name=a value=again>Re-subscribe</button> <input type=submit name=a value="Confirm">')}<p>Unsubscribe from this list</p>`, 'left', 'a=Confirm'],
  'asks for the address': [form('<label>Email <input name=email type=email required></label><input type=submit value=Unsubscribe>'), 'left', 'email=me%40mail.example'],
  'a list of choices with all': [form('<label><input type=checkbox name=news checked> Weekly news</label><label><input type=checkbox name=all value=1> Unsubscribe from all emails</label><button>Save preferences</button>'), 'left', 'all=1'],
  'a list of choices without all': [form('<label><input type=checkbox name=news checked> Weekly news</label><label><input type=checkbox name=offers checked> Offers</label><button>Update</button>') + '<p>Unsubscribe or change what you get</p>', 'stuck'],
  'a link': ['<p>Sorry to see you go.</p><a href="/">Home</a> <a href="/done" target=_blank>Unsubscribe me</a>', 'left'],
  'made by a script': ['<div id=r></div><script>setTimeout(() => { r.innerHTML = "<button>Unsubscribe</button>"; r.firstChild.onclick = () => setTimeout(() => { r.innerHTML = "<p>You\u2019re now unsubscribed</p>" }, 1200) }, 900)</script>', 'left'],
  'asks the browser': [`<button onclick="if (confirm('Sure?')) location = '/done'">Unsubscribe</button>`, 'left'],
  'Indonesian': [`<p>Klik tombol di bawah untuk berhenti berlangganan.</p>${form('<button>Berhenti berlangganan</button>', 'data-to=id')}`, 'left'],
  'German': [form('<button type=button>Abbrechen</button><button>Newsletter abbestellen</button>'), 'left'],
  'signing in': ['<p>Sign in to change what you get</p><form><input name=u><input type=password><button>Continue</button></form><a href=/done>Unsubscribe help</a>', 'stuck'],
  'a riddle': [form('<div class=g-recaptcha style="width:300px;height:78px"></div><button>Unsubscribe</button>'), 'stuck'],
  'a reason is wanted': [form('<textarea name=why required></textarea><button>Unsubscribe</button>'), 'stuck'],
  'something else': ['<h1>Page not found</h1><a href="/">Home</a>', 'stuck'],
  'a promise only': ['<p>Once you press the button in the app, you will no longer receive mail.</p>', 'stuck'],
  'news about leaving': ['<p>Subscribe to our newsletter</p><form><input type=email name=email><button>Subscribe</button></form>', 'stuck'],
};
(async () => {
  const browser = await webkit.launch();
  const results = await Promise.all(Object.entries(pages).map(async ([name, [html, want, gone]]) => {
    const page = await (await browser.newContext()).newPage();
    let got = '';
    await page.route('**/*', route => {
      const there = route.request().url().includes('/done');
      if (there) got = route.request().postData() || '';
      route.fulfill({ contentType: 'text/html;charset=utf-8', body: `<!doctype html><title>${there ? 'Done' : 'Mail'}</title>${there ? done : html}` });
    });
    await page.goto('https://list.example/leave');
    // The same waiting as in mac/src/visit.rs.
    let last = Date.now(), said, pressed = [];
    for (const since = Date.now(); Date.now() - since < 20000; await page.waitForTimeout(300)) {
      said = await page.evaluate(`(${script})("me@mail.example", ${JSON.stringify(pressed)})`).catch(() => 'wait');
      if (said === 'left' || said === 'stuck' && Date.now() - last > 4000) break;
      if (said.startsWith('pressed ')) { pressed.push(said.slice(8)); last = Date.now(); await page.waitForTimeout(700); }
    }
    const good = said === want && (!gone || got.includes(gone));
    return `${good ? 'good' : 'BAD '} ${name}: ${said}${pressed.length ? ', pressed ' + pressed.join(' + ') : ''}${got ? ', sent ' + got : ''}`;
  }));
  await browser.close();
  console.log(results.join('\n'));
  process.exit(results.some(line => line.startsWith('BAD')) ? 1 : 0);
})();
