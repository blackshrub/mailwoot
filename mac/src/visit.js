// Runs on the page that a sender keeps for whoever wants to leave, and does there what the person would do. Gives "left" once the page says so,
// "wait" while there is nothing to read, "stuck" when only the person can go on, or "pressed" with the words on what it pressed.
(address, pressed) => {
  const seen = one => { const area = one.getBoundingClientRect(), style = getComputedStyle(one); return area.width > 0 && area.height > 0 && style.visibility !== 'hidden' && !one.disabled; };
  const all = what => [...document.querySelectorAll(what)].filter(seen);
  const plain = text => (text || '').replace(/[\u2018\u2019]/g, "'").replace(/\s+/g, ' ').trim().toLowerCase();
  if (!document.body) return 'wait';
  // Every line and every sentence speaks for itself: "If you unsubscribe, you will no longer receive our news." promises nothing yet.
  const said = document.body.innerText.split(/\n+|(?<=[.!?])\s+/).map(plain).filter(Boolean);
  if (!said.length) return 'wait';
  const maybe = /\?|\b(if|when|once|click|press|tap|enter|select|choose|to unsubscribe|to stop|want|would|wish|before|sure|jika|bila|klik|untuk berhenti|wenn|klicken|si vous|cliquez|haga clic)\b/;
  const over = new RegExp([
    /\b(been|are|now|were|already|successfully|is) (now |already |successfully |been )*(unsubscribed|opted[ -]out|removed)\b/, /^unsubscribed\b/, /\bunsubscri(be|bed|ption)( request)?( was| is| has been)? (successful|succeeded|complete|completed|confirmed|received|processed)/,
    /\bsuccessfully (unsubscribed|removed|opted)/, /\b(will|you'll) (no longer|not|never) (receive|get|be sent|hear)/, /\bwon't (receive|get|hear)/, /\b(preferences|settings|subscription) (have|has) been (saved|updated|cancell?ed)/,
    /berhasil berhenti|(telah|sudah) berhenti berlangganan|tidak akan (lagi )?menerima/, /(erfolgreich|wurden|wurde|sind) (\S+ ){0,4}(abgemeldet|ausgetragen)/, /(êtes|avez été) (bien )?(désabonné|désinscrit)|désinscription (a été |est )?(confirmée|prise en compte|réussie)/,
    /(ha sido|has sido|se ha) (dado de baja|cancelad)|se ha cancelado/, /(inscrição|assinatura) (foi )?cancelada/, /(bent|is) (\S+ ){0,2}(uitgeschreven|afgemeld)/,
  ].map(one => one.source).join('|'));
  if (said.some(line => over.test(line) && !maybe.test(line))) return 'left';
  // Whoever has to sign in, or to show that they are no program, does that themselves.
  if (all('input[type=password]').length || document.querySelector('iframe[src*=captcha], iframe[src*=turnstile], .g-recaptcha:not([data-size=invisible]), .h-captcha, .cf-turnstile')) return 'stuck';

  const words = one => plain(one.innerText || one.value || one.getAttribute('aria-label') || one.title);
  const leaves = /unsubscribe|opt[ -]?(me )?out|(remove|take) me|stop (receiving|sending|all|these)|leave (this|the) list|berhenti (ber)?langganan|abmelden|abbestellen|austragen|désabonn|désinscri|dar(me|se)? de baja|cancelar (la |mi )?(suscripci|inscri|assinatura)|descadastrar|uitschrijven|afmelden/;
  const agrees = /^(yes|confirm|submit|save|update|continue|proceed|ok|okay|ya|konfirmasi|kirim|simpan|lanjut|bestätigen|ja|confirmer|valider|oui|confirmar|sí|sim|enviar|bevestigen)\b/;
  const never = /re-?subscribe|\bsubscribe\b|keep|stay|remain|cancel$|go back|never ?mind|undo|pause|snooze|instead|less|fewer|privacy|terms|batal|tetap|abbrechen|annuler|report|why/;
  const everything = /\b(all|everything|every|any|semua|alle|alles|tous|toutes|todos|todas|todo)\b/;

  // A page that lists what one gets: "all" is what the person asked for. Without such a choice it is theirs to make.
  const label = one => plain((one.labels && [...one.labels].map(label => label.innerText).join(' ')) || one.closest('label')?.innerText || one.parentElement?.innerText).slice(0, 120);
  const choices = [...document.querySelectorAll('input[type=checkbox], input[type=radio]')].filter(one => !one.disabled && (seen(one) || (one.labels && [...one.labels].some(seen))));
  const none = choices.find(one => leaves.test(label(one)) && everything.test(label(one))) || choices.find(one => leaves.test(label(one)) && !never.test(label(one)));
  if (none && !none.checked) none.click();

  const things = all('button, input[type=submit], input[type=button], input[type=image], a[href], [role=button]').map(one => ({ one, said: words(one) }))
    .filter(({ one, said }) => said && said.length < 80 && !never.test(said.replace(/unsubscribe/g, '')) && !pressed.includes(said) && !/^(mailto|tel):/i.test(one.getAttribute('href') || ''));
  const worth = ({ one, said }) => (one.matches('a[href]') && !one.matches('[role=button]') ? 0 : 3) + (one.closest('form') ? 2 : 0) + (everything.test(said) ? 2 : 0) +
    (leaves.test(said) ? 10 : agrees.test(said) && one.closest('form') && (none || !choices.length) && said.length < 40 && leaves.test(plain(document.title + ' ' + document.body.innerText)) ? 5 : -100);
  const [best] = things.map(thing => ({ ...thing, worth: worth(thing) })).filter(thing => thing.worth > 0).sort((a, b) => b.worth - a.worth);
  if (!best) return 'stuck';

  // The page may ask whose address it is.
  for (const field of all('input[type=email], input[name*=mail i], input[id*=mail i]').filter(one => !one.value && !one.readOnly && /^(text|email)$/.test(one.type))) {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(field, address);
    for (const kind of ['input', 'change']) field.dispatchEvent(new Event(kind, { bubbles: true }));
  }
  const form = best.one.closest('form');
  if (form && [...form.elements].some(one => seen(one) && one.required && !one.value)) return 'stuck';
  // There is one window only, and nobody is there to answer a question of the page.
  best.one.removeAttribute('target');
  form?.removeAttribute('target');
  window.confirm = () => true;
  window.alert = () => {};
  best.one.click();
  return 'pressed ' + best.said;
}
