import { useEffect, useRef, useState } from "react";
import { t } from "../i18n";

export interface CategoryGroup {
  label: string;
  items: { id: string; label: string; indent?: boolean }[];
}

interface Props {
  groups: CategoryGroup[];
  value: string[];
  names: Map<string, string>;
  onChange: (ids: string[]) => void;
}

/** Multi-select for budget categories: the selected ones are always listed as
 * chips; a dropdown with a checkbox per category (grouped by area) selects and
 * deselects. The dropdown stays open so several can be ticked in one go. */
export function CategoryMultiSelect({ groups, value, names, onChange }: Props) {
  const [open, setOpen] = useState(false);
  const root = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const onDown = (e: MouseEvent) => {
      if (root.current && !root.current.contains(e.target as Node)) setOpen(false);
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setOpen(false);
    };
    document.addEventListener("mousedown", onDown);
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("mousedown", onDown);
      document.removeEventListener("keydown", onKey);
    };
  }, [open]);

  const toggle = (id: string) =>
    onChange(value.includes(id) ? value.filter((x) => x !== id) : [...value, id]);

  return (
    <div className="tag-input" ref={root}>
      <div className="tag-chips" aria-live="polite">
        {value.length === 0 && <span className="muted">{t("tags.noneSelected")}</span>}
        {value.map((id) => (
          <span className="tag-chip" key={id}>
            {names.get(id) ?? id}
            <button type="button" aria-label={`${t("tags.remove")}: ${names.get(id) ?? id}`} onClick={() => toggle(id)}>
              ×
            </button>
          </span>
        ))}
      </div>
      <button
        type="button"
        className="btn btn-sm tag-dropdown-toggle"
        aria-haspopup="listbox"
        aria-expanded={open}
        onClick={() => setOpen(!open)}
      >
        {t("budget.chooseCategories")} ({value.length}) {open ? "▲" : "▼"}
      </button>
      {open && (
        <div className="tag-dropdown category-dropdown" role="group" aria-label={t("budget.chooseCategories")}>
          {groups.map((g) => (
            <fieldset key={g.label} className="category-group">
              <legend>{g.label}</legend>
              {g.items.map((it) => (
                <label key={it.id} className={it.indent ? "inline-check indent" : "inline-check"}>
                  <input type="checkbox" checked={value.includes(it.id)} onChange={() => toggle(it.id)} />
                  {it.label}
                </label>
              ))}
            </fieldset>
          ))}
        </div>
      )}
    </div>
  );
}
