// GitHub Pages sends no headers for shared memory, and without them a browser gives a page one core. This adds them to our own files.
addEventListener('install', () => skipWaiting());
addEventListener('activate', e => e.waitUntil(clients.claim()));
addEventListener('fetch', e => {
  if (new URL(e.request.url).origin !== location.origin || (e.request.cache === 'only-if-cached' && e.request.mode !== 'same-origin')) return;
  e.respondWith(fetch(e.request).then(r => {
    if (!r.status || r.type === 'opaqueredirect') return r;
    const headers = new Headers(r.headers);
    headers.set('Cross-Origin-Opener-Policy', 'same-origin');
    headers.set('Cross-Origin-Embedder-Policy', 'require-corp');
    headers.set('Cross-Origin-Resource-Policy', 'same-origin');
    return new Response(r.body, { status: r.status, statusText: r.statusText, headers });
  }));
});
