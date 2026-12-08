// @vitest-environment jsdom
import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import App from "./App";

describe("App Monochrome UI", () => {
  it("renders VK Archive sidebar navigation, switches across all 7 views, and toggles theme", () => {
    render(<App />);

    expect(screen.getByText("VK Archive")).toBeTruthy();
    expect(screen.getByText("Загрузка диалогов")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: /^Альбомы$/i }));
    expect(screen.getByRole("heading", { name: "Фотоальбомы" })).toBeTruthy();
    expect(screen.getByRole("button", { name: /Скачать из ВК/i })).toBeTruthy();
    expect(screen.getByRole("button", { name: /Галерея/i })).toBeTruthy();
    expect(screen.getByRole("button", { name: /Повторы файлов/i })).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: /^Чаты$/i }));
    expect(screen.getByPlaceholderText(/Поиск по сообщениям и голосовым/i)).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: /^Голосовые$/i }));
    expect(screen.getByText("Голосовые сообщения")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: /^Статистика$/i }));
    expect(screen.getByRole("heading", { name: "Статистика" })).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: /^Импорт ZIP$/i }));
    expect(screen.getByText("Импорт архива ВКонтакте")).toBeTruthy();

    expect(screen.queryByTitle("Переключить тему оформления")).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: /^Настройки$/i }));
    expect(screen.getByText("Аккаунт ВКонтакте")).toBeTruthy();
    expect(screen.getByText(/Вход по токену/i)).toBeTruthy();
    expect(screen.getByText(/Открыть vkhost\.github\.io/i)).toBeTruthy();
    expect(screen.getByText(/^Оформление$/i)).toBeTruthy();
    expect(screen.getByText("Monokai")).toBeTruthy();
    expect(screen.getByText("Monokai Pink")).toBeTruthy();
    expect(screen.getByText("Dracula")).toBeTruthy();
    expect(screen.getByText("Nord")).toBeTruthy();
    expect(screen.getByText(/^Обновления$/i)).toBeTruthy();
    expect(screen.getByText(/^О программе$/i)).toBeTruthy();
    expect(screen.getByRole("button", { name: /Поддержать проект/i })).toBeTruthy();
    expect(screen.getAllByText(/ItsLouan/i).length).toBeGreaterThan(0);
    expect(screen.queryByText(/Войти через VK ID/i)).toBeNull();
    expect(screen.getByText(/Конвертировать фото HEIC в JPG/i)).toBeTruthy();

    expect(document.documentElement.classList.contains("dark")).toBe(true);
    fireEvent.click(screen.getByRole("button", { name: /Monokai Pink/i }));
    expect(document.documentElement.classList.contains("monokai-pink")).toBe(true);
  });
});
