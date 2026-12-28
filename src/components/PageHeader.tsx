import type { ReactNode } from "react";

/** Standard page header (redesign §3): title, optional short description, and
 * optional primary actions on the right. */
export function PageHeader({
  title,
  description,
  children,
}: {
  title: string;
  description?: string;
  children?: ReactNode;
}) {
  return (
    <header className="page-header">
      <div className="page-header-text">
        <h1>{title}</h1>
        {description && <p className="muted">{description}</p>}
      </div>
      {children && <div className="header-actions">{children}</div>}
    </header>
  );
}
