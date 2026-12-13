# Gap-Analyse für Splee als Multichannel Sales CRM

Stand der Prüfung: 13. Dezember 2026. Grundlage sind [Iweisc/splee](https://github.com/Iweisc/splee) bei `e14e6cc` und der [AladinApps-Fork](https://github.com/AladinApps/splee) bei `4237721` vor dieser Erweiterung. Die folgenden Status beschreiben diesen Ausgangsstand. Schnittstellen sind ab dem Präfix `/api` angegeben.

## 1. Bereits vollständig vorhanden

| Anforderung | Fundstelle | Einrichtung in der Oberfläche |
|---|---|---|
| Leads und Firmen suchen, filtern, zu Kampagnen zuordnen und in Gruppen bearbeiten | `leads`, `companies`, `segments`. `backend/src/routes/leads.rs`, `routes/api_v1/leads.rs`, `frontend/src/components/app/work/leads-view.tsx`. `GET /projects/{id}/leads`, `POST /projects/{id}/leads/{move,status,assign}`, `GET /projects/{id}/leads/export`. | Im Projekt **Leads** öffnen, nach Status, Verantwortlichen oder weiteren Merkmalen filtern, Zeilen markieren und im Menü verschieben oder bearbeiten. |
| CSV- und Excel-Import mit Spaltenzuordnung | `routes/imports.rs`, `routes/util_table.rs`, `routes/util_lead_import.rs`, `imports`. `POST /projects/{id}/import/preview`, `POST /projects/{id}/import`. | Unter **Import** CSV, XLSX, XLSM, XLS oder ODS auswählen, Spalten zuordnen und optional eine Kampagne wählen. |
| Dublettenerkennung beim Import und beim Aufnehmen von Leads | `routes/util_lead_import.rs`, `routes/dedup_lists.rs`, `dedup_lists`, `dedup_list_entries`, Lead- und Firmenindizes. | Vorschau im **Import** prüfen. Unter **Do-not-contact** bzw. **Hidden companies** bestehende Sperr- und Ausschlussregeln pflegen. |
| Kanban und Tabelle, Drag-and-drop, Verantwortliche, Verkaufschancen und Auftragswerte | `deal_stages`, `deals`, `backend/src/deals.rs`, `routes/deals.rs`, `frontend/src/app/app/pipeline/page.tsx`, `pipeline-board.tsx`. `GET /pipeline`, `POST /deals`, `PATCH /deals/{id}`, `POST /deals/{id}/move`. | **Pipeline** öffnen und zwischen Board und Liste wechseln. Deals ziehen oder auf Mobilgeräten die Station im Menü wählen. Unter **Settings** Stationen und Wahrscheinlichkeiten ändern. |
| Wiedervorlagen und zentrale Ansichten für fällige Anrufe, Freigaben und offene Antworten | `lead_reminders`, `calls`, `email_messages`. `routes/reminders.rs`, `routes/calls.rs`, `routes/today.rs`. `GET /today`, `POST /leads/{id}/reminders`, `POST /reminders/{id}/done`, `POST /calls/{id}/log`. | Eine Wiedervorlage beim Lead anlegen. **Today** führt fällige beziehungsweise überfällige Einträge, wartende Entwürfe und Antworten zusammen. Anrufergebnis in der Anrufansicht erfassen. |
| Klassische Kampagne speichern, pausieren und duplizieren | `segments`, `segment_steps`, `routes/segments.rs`, `routes/api_v1/campaigns.rs`, `segment-toggle.tsx`. `POST /projects/{id}/segments`, `POST /segments/{id}/{pause,duplicate}`. | In **Campaigns** einen Entwurf öffnen. Die Kopfzeile enthält **Pause** und **Duplicate**. |
| Globale Sperrliste, Versandfenster und Feiertage für native E-Mail-Kampagnen | `suppressions`, `suppression_lists`, `project_settings`, `segments`. `routes/suppressions.rs`, `routes/suppression_lists.rs`, `mail/sender.rs`. | **Do-not-contact** für Abmeldungen und Sperren verwenden. Unter **Schedule** Zeitzone, Versandfenster und freie Tage setzen. Kampagnen können ihre eigenen Versandzeiten übernehmen oder überschreiben. |
| Grundarchitektur und Schnittstellen | Rust/Axum, SQLx/Postgres, Next.js, `routes/api_v1`, `routes/mcp`, `docker-compose.yml`, `backend/Dockerfile.vercel`, [AGPL-3.0](../LICENSE). | Lokal mit Podman betreiben. In **API keys** Zugriff für REST und MCP verwalten, für gehosteten Betrieb die Quellcode-Verknüpfung bereitstellen. |

## 2. Vorhanden, aber konfigurationsbedürftig

| Anforderung | Fundstelle | Einrichtung in der Oberfläche |
|---|---|---|
| Versand, Antworterkennung und Antwortstopp bei nativer E-Mail | `email_messages`, `mailboxes`, `mail/inbound.rs`, `mail/sender.rs`, `routes/inbox.rs`. Native Klassifizierung erfasst Interesse, Frage, Absage, Abwesenheit, Abmeldung und Bounce. | Mailbox unter **Mailboxes** anbinden. **Inbox** zeigt Antworten. **Auto-replies** regelt Antwortentwürfe und Freigabe. **Follow-ups** zeigt die Folge-E-Mails. |
| LinkedIn und Telefon als manuelle Aktivitäten | `linkedin_messages`, `calls`, `routes/linkedin.rs`, `routes/calls.rs`; optionale Unipile-, Twilio- und weitere Telefonintegrationen. | Unter **LinkedIn** Schritte und Antworten manuell markieren. Unter **Calls** den Anruf ausführen und Ergebnis protokollieren. Anbieter für automatische Übermittlung und Anwahl sind optional. |
| Native Kampagnen- und E-Mail-Schrittanalyse | `routes/analytics.rs`, `email_messages`, `tracking`, `calls`, `deals`, `frontend/src/app/app/p/[projectId]/analytics/page.tsx`. `GET /projects/{id}/analytics` und die `/v1`-Variante. | In **Analytics** Zeitraum, Kampagne und Mailbox wählen. Öffnungen werden bei aktiviertem Tracking erfasst. Unter **Tracking** je Kampagne einstellen. |
| Eingeschränkte Freigaben und Testbetrieb | Native Draft-Freigaben, Kampagnenstart und `SENDING_ENABLED`. Im Fork prüft `backend/src/config.rs` den verwalteten Testmodus. | Entwürfe unter **Emails → Drafts** sichten. Die Testinstanz läuft mit deaktiviertem Versand und deaktivierten ausgehenden Hintergrundarbeitern. |
| Regeln und Webhooks | `plays`, `play_firings`, `backend/src/plays.rs`, `routes/plays.rs`, `rest_hooks.rs`; `GET/POST /projects/{id}/plays`. | **Plays** für unterstützte Ereignis-Aktions-Paare nutzen. Die Integrations- und Webhook-Konfiguration ist getrennt vom Kampagneneditor. |

## 3. Teilweise vorhanden

| Anforderung | Vorhanden und fehlender Anteil |
|---|---|
| Unbegrenzte individuelle Listen mit Mehrfachmitgliedschaft | Die importierten AladinOutreach-Listen haben Mehrfachzuordnungen in `outreach_list_leads` und `outreach_list_companies`. Die UI zeigt sie unter **Campaigns** als importierte Listen. Native `segments` sind Kampagnen und `leads.segment_id` ist einzeln. Eine bearbeitbare, kampagnenunabhängige Listenverwaltung ist offen. |
| Tags, benutzerdefinierte Felder und Zustimmung | `leads.personalization` und Notizen speichern Importdetails. Es fehlen definierbare Felder und ein bearbeitbarer Kanal- und Einwilligungsnachweis je Lead. Sperren und Abmeldungen sind eigenständig vorhanden. |
| Export | CSV ist über **Leads** vorhanden. Excel wird importiert. Ein nativer XLSX-Export fehlt. |
| Kontakt- und Unternehmenshistorie | Lead-Detail zeigt E-Mails, LinkedIn, Texte, Anrufe, Tracking und Deals. Firmen-Detail bündelt Firmeninformationen und Kontakte. Die komplette kanalübergreifende Firmenchronik als eigene Ansicht fehlt. |
| Mehrere konfigurierbare Vertriebspipelines | Individuelle Stationen sind vorhanden. `deal_stages.org_id` und die automatische Zuordnung in `deals.rs` bilden eine gemeinsame Organisationspipeline. Die UI-Projektauswahl filtert Deals. Eigene Pipeline-Instanzen pro Organisation fehlen. |
| Vollständige Deal-Aktivitätshistorie | Lead-Timeline, letzter Kontakt, aktueller Stationswechsel und Audit/Webhooks liefern Teilinformationen. Eine lückenlose, direkt sichtbare Historie aller Deal-Mutationen und Aktivitäten fehlt. |
| Zentrale Aufgaben | Today zeigt Anrufe, Antworten, Freigaben, fällige und überfällige Erinnerungen. Der LinkedIn-Kanal hat eine eigene Ansicht. Aufgaben aus einem kanalübergreifenden Workflow sowie deren Abschluss mit Ergebnis fehlen zentral. |
| Reporting und Drill-down | Native Analytics enthält Zustellung, Öffnungen und Klicks, Antwortrate, Termine, Anrufe und Erreichbarkeit, Aufträge, Umsatz und Kosten. Der Fork enthält historische AladinOutreach-Tageswerte unter **Campaigns**. Die Analyse nutzt native Kampagnen- beziehungsweise E-Mail-Schritt-IDs. Einheitliche Workflow-Schritt-IDs, manuelle Ergebnisse, Vernetzungs- und Schritt-Conversion-Raten und ein vollständiger Lead-Drill-down fehlen. |
| Deutsche und englische Oberfläche | Splee hat 32 Sprachen für Nachrichten. Die native Oberfläche ist überwiegend Englisch. Der Fork enthält deutsche Texte für importierte Kampagnenergebnisse. Eine Anwendungslokalisierung und ein Sprachumschalter fehlen. |

## 4. Noch nicht vorhanden

- Visueller Editor mit frei verbindbaren Knoten, Antwortzweigen und wiederverwendbaren kanalübergreifenden Vorlagen. Der bestehende importierte `segment_steps`-Ablauf ist eine lineare E-Mail-Folge.
- Dauerhafter Workflow-Stand je Lead mit Version, Fälligkeit, Abschluss, kontrollierter Wiederaufnahme und nachvollziehbaren Schrittergebnissen.
- Konfigurierbare Aktionen für Liste, Deal-Station, manuellen Task und Webhook in derselben Sequenz.
- Regelbasierte, kontrollierte Freigaben und kanalbezogene Einwilligungsprüfung für den gesamten Workflow.
- REST- und MCP-Oberflächen für die neuen Workflow-, Listen- und Aufgabenobjekte.
- Automatisierte Tests für einen durchgehenden kanalübergreifenden Ablauf, Antwortzweige, manuelle Aufgaben und daraus abgeleitete Kennzahlen.

## Priorisierter Implementierungsplan

1. **Workflow-Grundlage und Testvorlage.** Native Kampagnen (`segments`) als Rahmen beibehalten, versionierte Graphen und Zustände je Lead ergänzen. Mit einer Vorlagenkampagne die Tage 1, 3, 6, 7, 10 und 14 prüfen. Manuelle Aktivitäten erfassen. E-Mail-Schritte zunächst an native Freigaben anbinden. Tests müssen reale Übermittlung ausschließen.
2. **Listen und Berechtigungen.** Listen getrennt von Kampagnen speichern, vorhandene Importzuordnungen übernehmen und Leads über die Splee-Ansichten filtern. Tags, Felder, Kanalnachweise und XLSX-Export in die bestehenden Lead- und Importkomponenten integrieren.
3. **Vertriebspipelines.** Vorhandene Stufen, Deals, Kanban und Tabelle weiterverwenden. Zusätzliche Pipelines und den Stationsverlauf ergänzen. Antwortzweige können in eine Pipeline einordnen, wobei eine Verkaufschance für denselben Lead vor Duplikaten geschützt wird.
4. **Today und Reporting.** Aufgaben mit Ergebnis im Today-Dashboard bereitstellen. Workflow-Ereignisse mit den nativen Mail-, Tracking-, Anruf- und Deal-Daten verknüpfen. Kennzahlen bis zum Lead aufschlüsseln und unterschiedliche Währungen getrennt anzeigen.
5. **Schnittstellen und Betrieb.** Ergänzende REST- und MCP-Endpunkte auf denselben Berechtigungsprüfungen aufbauen. Deutsch und Englisch für neue Ansichten anbieten und die bestehende Oberfläche schrittweise lokalisieren. Migrationen additiv halten und die bisherigen Kampagnenwege weiter testen. Anbieteradapter separat konfigurieren und die Testumgebung ohne Live-Aktionen verifizieren.

## Bedienung der Erweiterung

| Bereich | Schritte in Splee |
|---|---|
| Leadlisten | **Leads** im Projekt öffnen, eine Liste anlegen oder auswählen und umbenennen. Kontakte in der Tabelle markieren und zur Liste hinzufügen. Ein Lead kann gleichzeitig in mehreren Listen stehen. Listen- und Tagfilter gelten auch beim Export. Unter **Export Excel** wird eine XLSX-Datei erstellt. |
| Tags, Felder, Berechtigungen | Im Lead **Tags, Felder und Kontaktkanäle** aufklappen. Für E-Mail, LinkedIn und Telefon lassen sich der Zulässigkeitsstatus und seine Grundlage pflegen. Die Details und die Personen- und Firmenchronik öffnen sich über die Leadansicht beziehungsweise **Aktivitäten** bei Firmen. |
| Vertriebspipelines | Unter **Pipeline** eine Pipeline anlegen, auswählen und mit **Edit stages** bearbeiten. Board und List zeigen die ausgewählte Pipeline. In der Dealansicht zeigt **Deal-Verlauf** die erfassten Änderungen seit der Migration. |
| Kampagnenworkflow | Eine Kampagne öffnen und **Workflow** wählen. **Multichannel · 14 Tage** laden oder Schritte hinzufügen, positionieren und über **Verbinden** verknüpfen. Workflow speichern, pausieren oder fortsetzen. Die native Aktion **Duplicate** erstellt eine pausierte Kopie des Ablaufs. |
| Leads und Freigabe | Leads aus einer Projektliste oder per Lead-ID aufnehmen. E-Mail-Schritte erstellen Entwürfe. Im Editor kann pro Schritt ein Teammitglied für die Freigabe festgelegt werden. **Schedule** liefert das Versandfenster und die freien Tage. Die globale Sperrliste und die hinterlegte E-Mail-Berechtigung gelten weiterhin. |
| Aufgaben und Auswertung | **Today** führt fällige Kampagnenaufgaben auf. Ergebnisse und Notizen lassen sich dort und im Workflow erfassen. Unter **Workflow-Analytics** zeigen KPI-Karten, Funnel, Zeitverlauf, Kampagnenvergleich und Schrittwerte die zugehörigen Leads. |

Die Vorlage legt am ersten Tag einen personalisierten E-Mail-Entwurf an, am dritten Tag eine manuelle LinkedIn-Aufgabe und am sechsten Tag eine Antwortentscheidung. Interesse führt zur Verkaufschance, eine Absage zum Abschluss. Bei Abwesenheit pausiert der Ablauf für drei Tage. Ohne Antwort ist das Follow-up für Tag sieben vorgesehen und nutzt dieselbe E-Mail-Konversation. Die Anrufaufgabe ist für Tag zehn vorgesehen und die abschließende Entscheidung für Tag vierzehn. Die Termine richten sich nach den tatsächlichen Freigaben, abgeschlossenen Aufgaben und dem Versandfenster.

```mermaid
flowchart TD
    A["Tag 1 · Personalisierte E-Mail"] --> B["Tag 3 · LinkedIn-Anfrage als Aufgabe"]
    B --> C{"Tag 6 · Antwort?"}
    C -->|Interesse| D["Verkaufschance anlegen und beenden"]
    C -->|Absage| E["Kampagne beenden"]
    C -->|Abwesenheit| F["Drei Tage warten"]
    C -->|Keine Antwort| G["Tag 7 · Follow-up im selben Verlauf"]
    F --> G
    G --> H["Tag 10 · Anruf als Aufgabe"]
    H --> I["Tag 14 · Ergebnis erfassen"]
```

## Schnittstellen und Betrieb

- Die Migrationen `0230_multichannel_crm.sql` und `0231_crm_deal_pipelines.sql` erweitern das vorhandene Schema. Die erste Migration übernimmt bestehende AladinOutreach-Listen und Mehrfachmitgliedschaften. Für Kampagnenhistorie, Originaldokumente und Kontakte verwendet die Erweiterung die vorhandenen Modelle.
- Die Oberfläche verwendet die Routen unter `/segments/{id}/workflow`, `/workflow-tasks`, `/projects/{id}/lead-lists`, `/pipeline` und `/pipelines`. REST-Zugriff mit API-Schlüssel steht für `GET /v1/projects/{id}/lead-lists`, `GET /v1/campaigns/{id}/workflow` und `GET /v1/campaigns/{id}/workflow/report` zur Verfügung. Der Bericht akzeptiert `node_id`, `outcome`, `metric`, `date` und `page`.
- MCP ergänzt `list_lead_lists`, `get_campaign_workflow` und `get_workflow_report`. Änderungen erfolgen über die authentifizierte Splee-Oberfläche und ihre internen REST-Routen.
- Selbst gehostet bearbeitet der Workflow-Worker fällige Schritte im Hintergrund. Auf Vercel ruft ein täglicher Cron-Job den geschützten Endpunkt `GET /api/workflows/scheduled` auf. Die Oberfläche kann fällige Schritte zusätzlich sofort verarbeiten. Der verwaltete Testmodus deaktiviert den Versand. Webhooks verwenden die vorhandenen Projektintegrationen und das Ereignis `workflow.step`.
- Die Leitkennzahl für Zustellung zieht gemeldete Bounces von gesendeten E-Mails ab. Öffnungs- und Klickraten beziehen sich auf dafür erfasste E-Mails. Die Kostenzahlen basieren auf den in Splee gespeicherten E-Mail-Kosten in USD. Deal-Umsätze werden nach Währung ausgewiesen.
- Der Sprachumschalter deckt Workflow, Aufgaben und dessen Reporting ab. Die vollständige Übersetzung älterer Splee-Seiten bleibt offen. LinkedIn- und Anrufschritte werden im Workflow manuell erledigt und protokolliert.
- Archivierte Schritte lassen sich über **AladinOutreach-Ablauf übernehmen** als pausierten Workflow zurückholen. Der Import verwendet vorhandene Texte und Tagesabstände. Die bisherigen Kennzahlen und Dokumente sind im Kampagnenverlauf verfügbar. Die Einrichtung erzeugt keine neuen Zustellereignisse und startet keine Kontakte.

## Abnahme mit Testdaten

Der durchgehende PostgreSQL-Test belegt die vier Antwortpfade der Vorlage, einen zusätzlichen Fall zur manuellen Antwortprüfung, den Schutz vor doppelter Aufnahme, das Pausieren, die Zuweisung einer E-Mail-Freigabe, die Zuordnung zur gewählten Pipeline und Lead-Drill-downs im Bericht. Markierte E-Mail-Freigaben werden nach einer Textänderung wieder als Entwurf behandelt. Versandereignisse werden für die Berechnung ausschließlich in der isolierten Testdatenbank simuliert.

Weitere Tests decken den Excel-Export mit Textwerten, die bestehenden Deal- und Freigabewege und MCP ab. In Chrome wurden der Editor mit Drag-and-drop, Mehrfachlisten, XLSX-Download, Duplizieren, Firmenaktivitäten, Bericht, REST, MCP und die mobile Darstellung mit Sprachumschaltung überprüft.
