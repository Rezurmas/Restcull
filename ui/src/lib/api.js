// Thin fetch helpers: JSON in, JSON out, server text as the error message.
async function parse(r) {
  const t = await r.text();
  if (!r.ok) throw new Error(t || `${r.status} ${r.statusText}`);
  return t ? JSON.parse(t) : null;
}

export const getJSON = (url) => fetch(url).then(parse);

export const postJSON = (url, body) =>
  fetch(url, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) }).then(parse);

// All photos of a folder, page by page (keyset pagination on order_key, id).
export async function fetchAllPhotos(dirId) {
  const all = [];
  let total = 0, key = null, last = null;
  for (;;) {
    const q = key === null ? '' : `&after_key=${key}&after_id=${last}`;
    const data = await getJSON(`/api/photos?dir=${dirId}&limit=1000${q}`);
    total = data.total;
    if (data.items.length === 0) break;
    all.push(...data.items);
    const tail = data.items[data.items.length - 1];
    key = tail.order_key; last = tail.id;
  }
  return { items: all, total };
}
