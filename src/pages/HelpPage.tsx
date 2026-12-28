import { messages, t } from "../i18n";

/** Help / onboarding page (redesign spec §4). Content is i18n-driven so it
 * switches with the language setting. Includes the PayPal CSV export tutorial. */
export function HelpPage() {
  const help = messages().help;
  return (
    <div className="page page-narrow">
      <header className="page-header">
        <div>
          <h1>{t("help.title")}</h1>
          <p className="muted">{help.subtitle}</p>
        </div>
      </header>

      <section className="panel help-highlight">
        <h2>{help.paypalTutorial.title}</h2>
        <p className="help-body">{help.paypalTutorial.body}</p>
      </section>

      {help.sections.map((s) => (
        <section key={s.title} className="panel">
          <h2>{s.title}</h2>
          <p className="help-body">{s.body}</p>
        </section>
      ))}
    </div>
  );
}
