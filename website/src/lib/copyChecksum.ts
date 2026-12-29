// Language switches replace the page body without reloading the document.
document.addEventListener('click', async (event) => {
  const button = event.target instanceof Element && event.target.closest<HTMLButtonElement>('button[data-sha256]');
  if (!button || button.disabled) return;
  const label = button.querySelector('span')!;
  const initial = label.textContent;
  button.disabled = true;
  try {
    await navigator.clipboard.writeText(button.dataset.sha256!);
    label.textContent = button.dataset.copied!;
  } catch {
    const details = button.parentElement!.querySelector('details')!;
    details.open = true;
    window.getSelection()?.selectAllChildren(details.querySelector('code.select-all')!);
    label.textContent = button.dataset.fallback!;
  } finally {
    setTimeout(() => { label.textContent = initial; button.disabled = false; }, 1800);
  }
});
