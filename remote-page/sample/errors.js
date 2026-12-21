'use strict';
// Every uncaught error, for the checks: the first one also goes in the title, where a headless run can read it.
window.ERRORS = [];
window.addEventListener('error', e => { ERRORS.push((e.message || 'error') + ' @ ' + String(e.filename).split('/').pop() + ':' + e.lineno); document.title = 'ERROR ' + ERRORS[0]; });
// Anything the page's policy refuses (with ?strict, served as the app's remote server serves it).
window.REFUSED = [];
document.addEventListener('securitypolicyviolation', e => { REFUSED.push(`${e.violatedDirective}: ${e.blockedURI || ''} @ ${String(e.sourceFile).split('/').pop()}:${e.lineNumber}`); });
