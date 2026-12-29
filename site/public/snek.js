const copy = document.querySelector("[data-prompt]");
copy.addEventListener("click", async () => {
	const label = copy.textContent;
	copy.disabled = true;
	try {
		await navigator.clipboard.writeText(copy.dataset.prompt);
		copy.textContent = "Copied";
	} catch {
		copy.textContent = "Couldn’t copy";
	}
	setTimeout(() => {
		copy.textContent = label;
		copy.disabled = false;
	}, 1600);
});
