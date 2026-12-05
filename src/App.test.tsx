// @vitest-environment jsdom
import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import App from "./App";

describe("App Monochrome UI", () => {
  it("renders sidebar navigation, switches across all 6 views, and toggles theme", () => {
    render(<App />);

    expect(screen.getByText("VK Local Archiver")).toBeTruthy();
    expect(screen.getByText("Архивация диалогов")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: /Поиск и чаты/i }));
    expect(screen.getByPlaceholderText(/Полнотекстовый поиск FTS5/i)).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: /Голосовые/i }));
    expect(screen.getByText("Голосовые сообщения и расшифровки")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: /Анализатор/i }));
    expect(screen.getByText("Анализатор переписок")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: /Импорт ZIP/i }));
    expect(screen.getByText("Импорт официального архива ВКонтакте (ZIP)")).toBeTruthy();

    expect(screen.queryByTitle("Переключить тему оформления")).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: /Настройки/i }));
    expect(screen.getByText("Настройки и безопасность")).toBeTruthy();
    expect(screen.getByText(/Как получить токен для входа/i)).toBeTruthy();
    expect(screen.getByText(/Открыть vkhost\.github\.io/i)).toBeTruthy();
    expect(screen.getByText(/Тема оформления/i)).toBeTruthy();
    expect(screen.getByText("Monokai")).toBeTruthy();
    expect(screen.getByText("Monokai Pink")).toBeTruthy();
    expect(screen.getByText("Dracula")).toBeTruthy();
    expect(screen.getByText("Nord")).toBeTruthy();
    expect(screen.getByText(/Обновления приложения/i)).toBeTruthy();
    expect(screen.getByText(/О приложении и использовании/i)).toBeTruthy();
    expect(screen.getAllByText(/ItsLouan/i).length).toBeGreaterThan(0);
    expect(screen.queryByText(/Войти через VK ID/i)).toBeNull();
    expect(
      screen.getByText(/Конвертировать HEIC-фотографии из документов в JPG/i)
    ).toBeTruthy();

    expect(document.documentElement.classList.contains("dark")).toBe(true);
    fireEvent.click(screen.getByRole("button", { name: /Monokai Pink/i }));
    expect(document.documentElement.classList.contains("monokai-pink")).toBe(true);
  });
});
