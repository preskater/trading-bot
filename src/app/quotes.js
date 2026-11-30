const fields = ['bid', 'ask', 'last', 'change'];

async function refreshQuotes() {
  const response = await fetch('/api/quotes', {
    headers: { accept: 'application/json' },
    credentials: 'same-origin',
  });
  if (!response.ok) return;

  const quotes = await response.json();
  for (const quote of quotes) {
    const row = document.querySelector(`[data-pair="${quote.pair}"]`);
    if (!row) continue;
    for (const field of fields) {
      const cell = row.querySelector(`[data-field="${field}"]`);
      if (cell) cell.textContent = quote[field];
    }
  }
}

setInterval(refreshQuotes, 5000);
document.addEventListener('visibilitychange', () => {
  if (!document.hidden) refreshQuotes();
});
