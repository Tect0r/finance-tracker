import type { ReactNode } from "react";

/** Standard empty state (redesign §3): a short explanation and optional primary
 * action buttons. */
export function EmptyState({
  title,
  message,
  children,
}: {
  title: string;
  message?: string;
  children?: ReactNode;
}) {
  return (
    <div className="placeholder-note">
      <p>{title}</p>
      {message && <p className="muted">{message}</p>}
      {children && (
        <div className="empty-actions">{children}</div>
      )}
    </div>
  );
}
