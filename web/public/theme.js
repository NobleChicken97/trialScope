// Resolve the palette before first paint: saved choice, then OS preference,
// then the TrialScope dark default. Kept external so the CloudFront CSP can
// stay `script-src 'self'` without an inline-script exception.
;(function () {
  try {
    var stored = localStorage.getItem('trialscope-theme')
    var light =
      stored === 'light' ||
      (stored !== 'dark' &&
        window.matchMedia &&
        window.matchMedia('(prefers-color-scheme: light)').matches)
    document.documentElement.dataset.theme = light ? 'light' : 'dark'
  } catch (error) {
    document.documentElement.dataset.theme = 'dark'
  }
})()
