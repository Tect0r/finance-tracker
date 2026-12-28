import type { Category } from "../types/category";
import { getQuickPickIds } from "../services/quickPicks";

interface CategorySelectProps {
  categories: Category[];
  value: string | null;
  onChange: (categoryId: string | null) => void;
  /** Label for the empty option. */
  placeholder?: string;
  /** Include inactive categories (default false). */
  includeInactive?: boolean;
  id?: string;
}

/** A dropdown of categories, grouped by their parent category. */
export function CategorySelect({
  categories,
  value,
  onChange,
  placeholder = "— none —",
  includeInactive = false,
  id,
}: CategorySelectProps) {
  // Parent categories are organizational only and can't be assigned — they
  // appear as <optgroup> labels (visible, but not selectable).
  const byId = new Map(categories.map((c) => [c.id, c]));
  const parentIds = new Set(
    categories.map((c) => c.parentId).filter((p): p is string => p != null),
  );
  const visible = categories.filter(
    (c) =>
      !parentIds.has(c.id) &&
      (includeInactive || c.active || c.id === value),
  );
  const types = ["income", "expense", "internal", "review"] as const;

  // Quick-pick: the user's chosen categories (or the defaults) shown first.
  const quickPicks = getQuickPickIds()
    .map((qid) => byId.get(qid))
    .filter((c): c is Category => c != null && visible.includes(c));

  // Order parent groups by type, then list the ungrouped (parentless)
  // categories under their type. Within each, keep the source order.
  const parentOrder = categories
    .filter((c) => parentIds.has(c.id))
    .sort((a, b) => types.indexOf(a.type) - types.indexOf(b.type));

  const childrenOf = (parentId: string) =>
    visible.filter((c) => c.parentId === parentId);

  const renderOption = (c: Category) => (
    <option key={c.id} value={c.id}>
      {c.name}
      {c.active ? "" : " (inactive)"}
    </option>
  );

  return (
    <select
      id={id}
      value={value ?? ""}
      onChange={(e) => onChange(e.target.value === "" ? null : e.target.value)}
    >
      <option value="">{placeholder}</option>
      {quickPicks.length > 0 && (
        <optgroup label="Quick pick">
          {quickPicks.map((c) => (
            <option key={`qp-${c.id}`} value={c.id}>
              {c.name}
              {c.active ? "" : " (archived)"}
            </option>
          ))}
        </optgroup>
      )}
      {parentOrder.map((parent) => {
        const group = childrenOf(parent.id);
        if (group.length === 0) return null;
        return (
          <optgroup key={parent.id} label={parent.name}>
            {group.map(renderOption)}
          </optgroup>
        );
      })}
      {types.map((t) => {
        const group = visible.filter((c) => c.type === t && c.parentId == null);
        if (group.length === 0) return null;
        return (
          <optgroup key={t} label={t}>
            {group.map(renderOption)}
          </optgroup>
        );
      })}
    </select>
  );
}
