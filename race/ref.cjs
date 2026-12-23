// The three real browsers on the same mails: time of parse, style and layout, height and picture. Nothing is fetched.
const { webkit, chromium, firefox } = require(process.env.PLAYWRIGHT || 'playwright-core');
const fs = require('fs'), which = process.argv[2], mails = process.argv[3] || 'mail2', wide = +(process.argv[4] || 700), out = process.argv[5] || 'g-' + which;
(async () => {
  const b = which === 'webkit' ? await webkit.launch() : which === 'firefox' ? await firefox.launch({ firefoxUserPrefs: { 'security.sandbox.content.read_path_whitelist': process.env.FONTS || '' } }) : await chromium.launch({ executablePath: '/usr/bin/chromium', args: ['--no-sandbox'] });
  const p = await (await b.newContext({ viewport: { width: wide, height: 900 }, deviceScaleFactor: +(process.env.DOTS || 1), javaScriptEnabled: true })).newPage();
  await p.route('**/*', r => r.request().url().startsWith('http://mail/') ? r.fulfill({ contentType: 'text/html', body: `<!doctype html><body style="margin:0"><iframe id=f style="border:0;width:${wide}px;height:900px"></iframe>` }) : r.abort());
  await p.goto('http://mail/');
  const lines = [];
  for (const n of fs.readdirSync(mails).sort()) {
    const html = fs.readFileSync(mails + '/' + n, 'utf8').replace(/<script[\s\S]*?<\/script>/gi, '');
    const [ms, h] = await p.evaluate(async html => { const run = () => { const d = document.getElementById('f').contentDocument; d.open(); d.write(html); d.close(); return d.documentElement.offsetHeight; }, tall = () => { const d = document.getElementById('f').contentDocument; return Math.max(d.documentElement.offsetHeight, d.documentElement.scrollHeight > 900 ? d.documentElement.scrollHeight : 0, d.body.scrollHeight > 900 ? d.body.scrollHeight : 0); };
      run(); const all = []; let h; for (let k = 0; k < 3; k++) { const t = performance.now(); for (let i = 0; i < 6; i++) h = run(); all.push((performance.now() - t) / 6); } await Promise.all([...document.getElementById('f').contentDocument.images].map(i => i.decode().catch(() => 0))); await new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r))); return [all.sort((a, b) => a - b)[1], tall()]; }, html);
    lines.push(`${n.replace('.html', '')} ${ms.toFixed(3)} 0 ${h}`);
    await p.evaluate(h => { const f = document.getElementById('f'); f.style.height = Math.min(h, 8000) + 'px'; }, h);
    await p.screenshot({ path: `${out}/${n.replace('.html', '')}.png`, clip: { x: 0, y: 0, width: wide, height: Math.max(1, Math.min(h, 8000)) }, fullPage: true });
    await p.evaluate(() => { document.getElementById('f').style.height = '900px'; });
  }
  fs.writeFileSync(out + '.txt', lines.join('\n') + '\n'); await b.close();
})().catch(e => { console.log(String(e).slice(0, 300)); process.exit(1); });
