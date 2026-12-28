import { useMemo, useState } from "react";
import type { Category } from "../types/category";
import {
  getQuickPickIds,
  setQuickPickIds,
  resetQuickPickIds,
  DEFAULT_QUICK_PICK_IDS,
} from "../services/quickPicks";

interface QuickPickEditorProps {
  categories: Category[];
  onClose: () => void;
  /** Called after the list is saved or reset, so callers can refresh. */
  onSaved?: () => void;
}

/**
 * Lets the user choose which categories appear in the "Quick pick" group at the
 * top of every category dropdown. Checking a category appends it to the list
 * (so check order = display order); unchecking removes it.
 */
export function QuickPickEditor({ categories, onClose, onSaved }: QuickPickEditorProps) {
  // Assignable categories only (parents are organizational, never assigned).
  const parentIds = useMemo(
    () =>
      new Set(
        categories.map((c) => c.parentId).filter((p): p is string => p != null),
      ),
    [categories],
  );
  const assignable = useMemo(
    () => categories.filter((c) => !parentIds.has(c.id) && c.active),
    [categories, parentIds],
  );
  const byId = useMemo(
    () => new Map(categories.map((c) => [c.id, c])),
    [categories],
  );

  // Selected ids, ordered. Start from the saved list, keeping only ids that
  // still exist as assignable categories.
  const [selected, setSelected] = useState<string[]>(() =>
    getQuickPickIds().filter((id) => assignable.some((c) => c.id === id)),
  );

  function toggle(id: string) {
    setSelected((cur) =>
      cur.includes(id) ? cur.filter((x) => x !== id) : [...cur, id],
    );
  }

  function move(id: string, dir: -1 | 1) {
    setSelected((cur) => {
      const i = cur.indexOf(id);
      const j = i + dir;
      if (i < 0 || j < 0 || j >= cur.length) return cur;
      const next = [...cur];
      [next[i], next[j]] = [next[j], next[i]];
      return next;
    });
  }

  function save() {
    setQuickPickIds(selected);
    onSaved?.();
    onClose();
  }

  function resetDefaults() {
    resetQuickPickIds();
    setSelected(
      DEFAULT_QUICK_PICK_IDS.filter((id) => assignable.some((c) => c.id === id)),
    );
  }

  // Group the *available* (unselected) categories by parent for browsing.
  const parents = categories.filter((c) => parentIds.has(c.id));
  const unselected = assignable.filter((c) => !selected.includes(c.id));
  const childrenOf = (pid: string) => unselected.filter((c) => c.parentId === pid);
  const standalone = unselected.filter((c) => c.parentId == null);

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div className="modal modal-wide" onClick={(e) => e.stopPropagation()}>
        <h2>Customize quick picks</h2>
        <p className="muted">
          Choose the categories that appear at the top of every category
          dropdown when categorizing transactions. The order here is the order
          they appear in.
        </p>

        <div className="qp-columns">
          <div className="qp-col">
            <h3 className="qp-col-title">Quick picks ({selected.length})</h3>
            {selected.length === 0 ? (
              <p className="muted">None selected — dropdowns show no quick-pick group.</p>
            ) : (
              <ul className="qp-selected-list">
                {selected.map((id, i) => {
                  const c = byId.get(id);
                  if (!c) return null;
                  return (
                    <li key={id} className="qp-selected-item">
                      <span className="qp-name">{c.name}</span>
                      <span className="qp-item-actions">
                        <button
                          type="button"
                          className="btn btn-sm"
                          disabled={i === 0}
                          onClick={() => move(id, -1)}
                          aria-label="Move up"
                        >
                          ↑
                        </button>
                        <button
                          type="button"
                          className="btn btn-sm"
                          disabled={i === selected.length - 1}
                          onClick={() => move(id, 1)}
                          aria-label="Move down"
                        >
                          ↓
                        </button>
                        <button
                          type="button"
                          className="btn btn-sm btn-danger"
                          onClick={() => toggle(id)}
                          aria-label="Remove"
                        >
                          ✕
                        </button>
                      </span>
                    </li>
                  );
                })}
              </ul>
            )}
          </div>

          <div className="qp-col">
            <h3 className="qp-col-title">Available categories</h3>
            <div className="qp-available">
              {parents.map((p) => {
                const kids = childrenOf(p.id);
                if (kids.length === 0) return null;
                return (
                  <div key={p.id} className="qp-group">
                    <div className="qp-group-label">{p.name}</div>
                    {kids.map((c) => (
                      <label key={c.id} className="qp-available-item">
                        <input type="checkbox" checked={false} onChange={() => toggle(c.id)} />
                        {c.name}
                      </label>
                    ))}
                  </div>
                );
              })}
              {standalone.length > 0 && (
                <div className="qp-group">
                  <div className="qp-group-label">Other</div>
                  {standalone.map((c) => (
                    <label key={c.id} className="qp-available-item">
                      <input type="checkbox" checked={false} onChange={() => toggle(c.id)} />
                      {c.name}
                    </label>
                  ))}
                </div>
              )}
              {unselected.length === 0 && (
                <p className="muted">All assignable categories are selected.</p>
              )}
            </div>
          </div>
        </div>

        <div className="modal-actions">
          <button type="button" className="btn" onClick={resetDefaults}>
            Reset to defaults
          </button>
          <span style={{ flex: 1 }} />
          <button type="button" className="btn" onClick={onClose}>
            Cancel
          </button>
          <button type="button" className="btn btn-primary" onClick={save}>
            Save quick picks
          </button>
        </div>
      </div>
    </div>
  );
}
