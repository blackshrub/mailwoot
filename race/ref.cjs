// The two real browsers on the same mails: time of parse, style and layout, height and picture. Nothing is fetched.
const { webkit, chromium } = require('/scratch/work/myplan-android-102/app/node_modules/playwright-core');
const fs = require('fs'), which = process.argv[2], out = 'g-' + which;
(async () => {
  const b = which === 'webkit' ? await webkit.launch() : await chromium.launch({ executablePath: '/usr/bin/chromium', args: ['--no-sandbox'] });
  const p = await (await b.newContext({ viewport: { width: 700, height: 900 }, javaScriptEnabled: true })).newPage();
  await p.route('**/*', r => r.request().url().startsWith('http://surat/') ? r.fulfill({ contentType: 'text/html', body: '<!doctype html><body style="margin:0"><iframe id=f style="border:0;width:700px;height:900px"></iframe>' }) : r.abort());
  await p.goto('http://surat/');
  const lines = [];
  for (const n of fs.readdirSync('surat2').sort()) {
    const html = fs.readFileSync('surat2/' + n, 'utf8').replace(/<script[\s\S]*?<\/script>/gi, '');
    const [ms, h] = await p.evaluate(html => { const run = () => { const d = document.getElementById('f').contentDocument; d.open(); d.write(html); d.close(); return d.documentElement.offsetHeight; }, tall = () => { const d = document.getElementById('f').contentDocument; return Math.max(d.documentElement.offsetHeight, d.documentElement.scrollHeight > 900 ? d.documentElement.scrollHeight : 0, d.body.scrollHeight > 900 ? d.body.scrollHeight : 0); };
      run(); const all = []; let h; for (let k = 0; k < 3; k++) { const t = performance.now(); for (let i = 0; i < 6; i++) h = run(); all.push((performance.now() - t) / 6); } return [all.sort((a, b) => a - b)[1], tall()]; }, html);
    lines.push(`${n.replace('.html', '')} ${ms.toFixed(3)} 0 ${h}`);
    await p.evaluate(h => { const f = document.getElementById('f'); f.style.height = Math.min(h, 8000) + 'px'; }, h);
    await p.screenshot({ path: `${out}/${n.replace('.html', '')}.png`, clip: { x: 0, y: 0, width: 700, height: Math.max(1, Math.min(h, 8000)) }, fullPage: true });
    await p.evaluate(() => { document.getElementById('f').style.height = '900px'; });
  }
  fs.writeFileSync(out + '.txt', lines.join('\n') + '\n'); await b.close();
})().catch(e => { console.log(String(e).slice(0, 300)); process.exit(1); });
