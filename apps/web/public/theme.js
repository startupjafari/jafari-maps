// Applies the saved theme and language before the first paint. A file, not an
// inline script, so that a strict Content-Security-Policy can stay strict.
(function () {
  var s = {};
  try {
    s = JSON.parse(localStorage.getItem('jm.settings') || '{}');
  } catch (e) {}
  var d = document.documentElement;
  var light = s.theme === 'light' || (s.theme !== 'dark' && matchMedia('(prefers-color-scheme: light)').matches);
  d.dataset.theme = light ? 'light' : 'dark';
  if (s.language) d.lang = s.language;
})();
