document.getElementById("sendBtn").addEventListener("click", async () => {
  const statusEl = document.getElementById("status");
  const pairing = document.getElementById("pairing").value.trim();
  const [portStr, nonce] = pairing.split(":");

  const port = Number(portStr);
  if (!Number.isInteger(port) || port < 1 || port > 65535 || !nonce) {
    statusEl.textContent = "Укажите корректный код подключения (port:nonce) из Настроек приложения.";
    return;
  }

  try {
    const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
    const url = tab && tab.url ? tab.url : "";
    if (!url.startsWith("https://oauth.vk.com/blank.html#") || !url.includes("access_token=")) {
      statusEl.textContent =
        "Активная вкладка должна быть https://oauth.vk.com/blank.html#access_token=...";
      return;
    }

    const resp = await fetch(`http://127.0.0.1:${port}/token`, {
      method: "POST",
      headers: {
        "Content-Type": "application/json",
        "X-Bridge-Nonce": nonce,
      },
      body: JSON.stringify({ rawInput: url }),
    });

    if (resp.ok) {
      statusEl.textContent = "Готово! Токен передан в VK Local Archiver.";
    } else {
      statusEl.textContent = `Ошибка передачи (HTTP ${resp.status}). Проверьте код подключения.`;
    }
  } catch (err) {
    statusEl.textContent = `Не удалось подключиться к приложению: ${err.message}`;
  }
});
