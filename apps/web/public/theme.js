// Applies the saved theme and language before the first paint. A file, not an
// inline script, so that a strict Content-Security-Policy can stay strict.
(function () {
  var s = {};
  try {
    s = JSON.parse(localStorage.getItem('jm.settings') || '{}');
  } catch (e) {}
  var d = document.documentElement;
  // A link may ask for a style of its own: STYLE_FACTS in src/lib/settings.ts.
  var link = /[#&]st=(?:(light|terrain|mono)|midnight|satellite|tactical)(?=&|$)/.exec(location.hash);
  var light = link ? !!link[1] : s.theme === 'light' || (s.theme !== 'dark' && matchMedia('(prefers-color-scheme: light)').matches);
  d.dataset.theme = light ? 'light' : 'dark';
  if (s.language) d.lang = s.language;
})();
