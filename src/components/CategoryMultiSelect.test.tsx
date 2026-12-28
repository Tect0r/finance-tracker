// @vitest-environment jsdom
import { describe, expect, it } from "vitest";
import { act, createElement, useState } from "react";
import { createRoot } from "react-dom/client";
import { CategoryMultiSelect } from "./CategoryMultiSelect";

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const names = new Map([["a", "Food"], ["b", "Groceries"], ["c", "Eating Out"]]);
const groups = [
  { label: "Food", items: [{ id: "a", label: "All Food" }, { id: "b", label: "Groceries", indent: true }, { id: "c", label: "Eating Out", indent: true }] },
];

function Harness({ out }: { out: (v: string[]) => void }) {
  const [v, setV] = useState<string[]>([]);
  return createElement(CategoryMultiSelect, { groups, names, value: v, onChange: (n: string[]) => { setV(n); out(n); } });
}

describe("CategoryMultiSelect", () => {
  it("keeps the dropdown open while ticking several categories", async () => {
    const host = document.createElement("div");
    document.body.appendChild(host);
    let latest: string[] = [];
    await act(async () => { createRoot(host).render(createElement(Harness, { out: (v) => (latest = v) })); });
    await act(async () => (host.querySelector("button.tag-dropdown-toggle") as HTMLButtonElement).click());
    const boxes = () => Array.from(host.querySelectorAll<HTMLInputElement>('input[type="checkbox"]'));
    await act(async () => boxes()[1].click());
    await act(async () => boxes()[2].click());
    expect(latest).toEqual(["b", "c"]);
    expect(boxes().length).toBe(3); // still open
    expect(host.querySelectorAll(".tag-chips .tag-chip").length).toBe(2);
    await act(async () => boxes()[1].click());
    expect(latest).toEqual(["c"]);
  });
});
