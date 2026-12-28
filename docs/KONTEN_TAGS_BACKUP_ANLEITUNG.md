# Konten, Importe, Überweisungen, Budgets, Backup & Wiederherstellung

Kurzanleitung für das Multi-Konto-Upgrade. Alle Daten bleiben lokal auf deinem Rechner.

## 1. Wo liegen meine Daten?

`%APPDATA%\com.localfinancetracker.app\`

| Datei / Ordner | Inhalt |
|---|---|
| `finance.db` | alle Buchungen, Konten, Regeln, Budgets, Einstellungen |
| `ml_model.json` | gelerntes Kategorisierungsmodell |
| `backups\` | automatische Sicherheitskopien (vor Upgrades und vor Wiederherstellungen) |

Die Daten liegen **nicht** im Installationsordner. Ein App-Update oder eine Neuinstallation behält sie automatisch; ein manueller Export/Import ist dafür nicht nötig.

## 2. Konten verwalten

- Seite **Konten**: Konto anlegen, umbenennen, Typ (Girokonto, Sparkonto, Kreditkarte, Bargeld, PayPal, …), Farbe/Icon, Reihenfolge ändern.
- Ein Konto mit Buchungen kann nicht gelöscht, nur **archiviert** werden. Archivierte Konten bleiben in der Historie gültig, erscheinen aber nicht mehr in der Auswahl.
- Bestehende Buchungen aus älteren Versionen wurden beim Upgrade automatisch einem Standardkonto zugeordnet. Du kannst es umbenennen.
- **Seitenleiste:** Oben wählst du „Gesamtübersicht“ (alle aktiven Konten) oder ein einzelnes Konto. Das filtert Dashboard, Buchungen, Auswertungen usw. **Budgetfortschritt** wird dadurch nicht verändert – er folgt allein den Einstellungen des Budgetabschnitts.
- Ist die gemerkte Auswahl ein archiviertes/gelöschtes Konto, springt die App auf „Gesamtübersicht“.

## 3. CSV-Import

1. Datei wählen und Spalten zuordnen (wie bisher, mehrere Dateien möglich).
2. **Konto wählen** – ohne Konto kann nicht importiert werden. Das aktuell in der Seitenleiste gewählte Konto ist vorausgewählt.
3. Import bestätigen.

- Doppelte Zeilen werden **pro Konto** erkannt: Dieselbe Datei erneut ins selbe Konto importiert nichts doppelt; dieselbe Zeile in zwei verschiedenen Konten ist erlaubt.
- Falsches Konto gewählt? In der Importhistorie lässt sich ein ganzer Import in ein anderes Konto verschieben (bei Konflikten wird abgebrochen, nichts wird geändert).
- PayPal-CSV funktioniert wie bisher (reichert Bankbuchungen an).

## 4. Interne Überweisungen

Eine Überweisung zwischen deinen Konten besteht aus zwei Buchungen (Abgang und Zugang).

- Die App **schlägt** Paare vor; du bestätigst oder lehnst ab. Nichts wird automatisch verknüpft.
- Verknüpfte Überweisungen zählen **nicht** als Einnahme, Ausgabe oder Budgetverbrauch. Beide Seiten bleiben auf ihrem jeweiligen Konto sichtbar.
- **Umbuchung lösen** stellt die normale Berechnung wieder her.
- Beide Seiten müssen auf verschiedenen Konten liegen.

## 5. Budgets: Kategorien mehrfach zuordnen

Tags gibt es in der Oberfläche nicht mehr – **Kategorien sind die Tags**. (Alte Tag-Daten bleiben in der Datenbank/in Backups erhalten, werden aber nicht mehr angezeigt oder bearbeitet.)

- **Mehrfachauswahl gilt in allen Budget-Bereichen**: Fixkosten, Geplantes Sparen, Flexible Umschläge und Geplante unregelmäßige Zahlungen (Dropdown mit Häkchen, eine Kategorie pro Zeile, die Liste zeigt die gewählten). Jede Buchung zählt pro Eintrag nur einmal.
- **Budgetabschnitte** (Flexible Umschläge) verknüpfen **mehrere Kategorien** (Dropdown mit Häkchen, die Liste zeigt die gewählten) sowie optional ein oder mehrere Konten.
  - Eine Buchung zählt höchstens **einmal** pro Budget, auch wenn mehrere der gewählten Kategorien passen.
  - Liegt eine Kategorie in mehreren Budgets, zählt die Buchung in **jedem** dieser Budgets einmal. Dann erscheint ein Hinweis (⚠).
  - **Ausgaben** zählen als Verbrauch; Erstattungen (positive Beträge) werden nicht abgezogen. Überweisungen zählen nie.
  - **Einnahmen-Kategorien** sind ebenfalls wählbar (Gruppe „Einnahmen“). Sie zählen als **Zufluss** („Zufluss: …“), nicht als Verbrauch: sie verursachen nie „überschritten“. Ein reines Einnahmen-Budget mindert das flexible Geld nicht.
  - „Buchungen anzeigen“ listet genau die Buchungen hinter den Werten.
- Status wird immer mit Text und Symbol angezeigt (✓ im Rahmen, ! fast aufgebraucht, ✕ überschritten), nie nur über Farbe.

## 6. Backup erstellen

**Einstellungen → Sicherung & Export → Vollständiges Backup erstellen.**

- Ergebnis: eine Datei `FinanceTracker-Backup-JJJJ-MM-TT.financebackup` mit allem: Konten, Buchungen, Importe, Überweisungen, Tags, Regeln, Kategorien, Budgets, Einstellungen, ML-Modell.
- Die Datei wird nach dem Schreiben geprüft (Prüfsummen).
- ⚠ **Nicht verschlüsselt.** Sie enthält deine Finanzdaten – an einem sicheren, privaten Ort ablegen. Die App speichert keine Zugangsdaten, daher stehen auch keine im Backup.
- Der alte „Datenbank sichern (.db)“-Button und der CSV-Export bleiben bestehen (CSV enthält jetzt `AccountId` und `Tags`).

## 7. Backup wiederherstellen

**Einstellungen → Import & Wiederherstellung → Vollständiges Backup wiederherstellen.**

1. Datei wählen. Die App prüft sie, ohne etwas zu ändern, und zeigt Datum, Version und Anzahl der Datensätze.
2. Bestätigen. Die Wiederherstellung **ersetzt** alle aktuellen Daten (kein Zusammenführen).
3. Vor dem Ersetzen legt die App automatisch `backups\safety-before-restore-<Zeit>.financebackup` mit dem bisherigen Stand an.
4. Das Backup wird in einem temporären Ordner entpackt, geprüft und bei Bedarf auf das aktuelle Schema migriert; erst dann werden die Dateien getauscht.

Abgelehnt wird (mit Meldung, aktuelle Daten bleiben unverändert): keine gültige Backup-Datei, beschädigte Prüfsumme, zu neues Dateiformat oder zu neues Datenbankschema (→ App aktualisieren).

Funktioniert auch auf einer frischen Installation: App installieren, Backup wiederherstellen.

## 8. Upgrades

Beim ersten Start einer neuen Version:

1. Ist ein Schema-Upgrade nötig, legt die App zuerst eine geprüfte Kopie `backups\pre-migration-v<alt>-<Zeit>.db` an. Schlägt das fehl, wird nicht migriert.
2. Jeder Migrationsschritt läuft in einer Transaktion mit Integritätsprüfung. Bei einem Fehler wird zurückgerollt; die alte Version bleibt gültig.
3. Eine Datenbank mit **neuerem** Schema als die App kennt wird nicht geöffnet (keine Datenverluste durch ältere App-Version).

## 9. Wenn etwas schiefgeht

| Situation | Was tun |
|---|---|
| Wiederherstellung meldet einen Fehler | Nichts ist verändert. Datei prüfen oder anderes Backup wählen. |
| Wiederherstellung war erfolgreich, aber falsches Backup | Erneut wiederherstellen, mit `backups\safety-before-restore-*.financebackup`. |
| App startet nach Update nicht / Migration fehlgeschlagen | App schließen. In `backups\` die neueste `pre-migration-*.db` suchen, `finance.db` (sowie `finance.db-wal`/`-shm`) im Datenordner wegsichern und die Kopie als `finance.db` einsetzen. Dann die vorherige App-Version starten und Fehler melden. |
| Meldung „Backup ist neuer als diese App“ | App auf die aktuelle Version aktualisieren, dann erneut versuchen. |
| App stürzt exakt während des Datei-Tauschs ab | Alte Datenbank liegt unter `backups\restore-tmp-*\old-finance.db`; als `finance.db` zurückkopieren. |
| Importiert ins falsche Konto | Importhistorie → Import in das richtige Konto verschieben. |
| Überweisung falsch verknüpft | Buchungen → Umbuchung lösen. |

Tipp: Vor größeren Aktionen (Massenimport, Regeln neu anwenden) ein vollständiges Backup erstellen.
