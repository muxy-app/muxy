(name => {
  const webview = window.chrome?.webview;
  if (!webview) return;
  const pending = new Map();
  let next = 1;
  webview.addEventListener('message', ({ data }) => {
    const waiting = pending.get(data?.id);
    if (!waiting) return;
    pending.delete(data.id);
    if (data.error === undefined) waiting.resolve(data.value);
    else waiting.reject(new Error(data.error));
  });
  const postMessage = body => new Promise((resolve, reject) => {
    const id = next++;
    pending.set(id, { resolve, reject });
    webview.postMessage(JSON.stringify([id, body]));
  });
  window.webkit = Object.freeze({
    messageHandlers: Object.freeze({ [name]: Object.freeze({ postMessage }) }),
  });
})
