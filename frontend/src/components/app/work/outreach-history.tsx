"use client";

import { useState } from "react";
import useSWR from "swr";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Card } from "@/components/ui/misc";
import { fetcher } from "@/hooks/use-me";
import { useAppLanguage } from "@/hooks/use-app-language";
import { api } from "@/lib/api";
import { cn } from "@/lib/utils";

type Totals = Record<string, number>;
type Phase = {
  id: string;
  dayOffset: number | null;
  zeitpunkt?: string;
  channel?: string;
  besprocheneAktion?: string;
  stepOrder?: number;
  date?: string;
  accepted: number;
  activityCount: number;
};
type Activity = {
  event_id: string;
  phase_id: string | null;
  occurred_at: string;
  event_kind: string;
  recipient_email?: string;
  quality?: string;
};
type Result = { id: string; phase_id: string | null; result: keyof typeof resultTypes; note: string; created_at: string };
type Archive = {
  history: { phases: Phase[]; activity: Activity[]; metrics: Totals; unknown: number; firms: number; recipients: number };
  documents: { id: string; phase_id: string | null; filename: string }[];
  results: Result[];
};

const metrics = [
  ["accepted", "Vom Anbieter angenommen", "Provider accepted"],
  ["delivered", "Zugestellt", "Delivered"],
  ["opened", "E-Mails mit Öffnung", "Emails opened"],
  ["clicked", "E-Mails mit Klick", "Emails clicked"],
] as const;
const resultTypes = { note: "Notiz", reply: "Antwort", interested: "Interesse", declined: "Absage", appointment: "Termin" };
const englishResults: typeof resultTypes = { note: "Note", reply: "Reply", interested: "Interested", declined: "Declined", appointment: "Appointment" };
const eventLabels: Record<string, string> = {
  resend_sent: "Versandt", resend_delivered: "Zugestellt", resend_opened: "Geöffnet", resend_clicked: "E-Mail-Klick",
  resend_bounced: "Bounce", resend_complained: "Beschwerde", pdf_link_click: "PDF-Link geöffnet",
};
const dateTime = new Intl.DateTimeFormat("de-DE", { dateStyle: "short", timeStyle: "short", timeZone: "Europe/Berlin" });
const dateOnly = new Intl.DateTimeFormat("de-DE", { dateStyle: "short", timeZone: "Europe/Berlin" });

function dateLabel(date: string, short = false) {
  const value = new Date(date);
  return Number.isNaN(value.valueOf()) ? date : (short ? dateOnly : dateTime).format(value);
}

export function OutreachHistory({ segmentId }: { segmentId: string }) {
  const { t, english } = useAppLanguage();
  const resultLabels = english ? englishResults : resultTypes;
  const phaseLabel = (phase: Phase) => phase.dayOffset == null ? phase.zeitpunkt || t("Schritt","Step") : `${t("Tag","Day")} ${phase.dayOffset}`;
  const path = `/segments/${segmentId}/outreach-history`;
  const { data, error, mutate } = useSWR<Archive | null>(path, fetcher);
  const [phaseId, setPhaseId] = useState<string | null>(null);
  const [result, setResult] = useState<keyof typeof resultTypes>("note");
  const [note, setNote] = useState("");
  const [saving, setSaving] = useState(false);

  if (error) return <Card className="p-4">{t("Der AladinOutreach-Verlauf konnte nicht geladen werden.", "The AladinOutreach history could not be loaded.")} <Button type="button" variant="ghost" onClick={() => void mutate()}>{t("Erneut laden","Retry")}</Button></Card>;
  if (!data) return null;

  const { history, documents, results } = data;
  const phase = history.phases.find((entry) => entry.id === phaseId);
  const filteredActivity = history.activity.filter((entry) => !phaseId || entry.phase_id === phaseId);
  const filteredDocuments = documents.filter((entry) => !phaseId || entry.phase_id === phaseId);
  const filteredResults = results.filter((entry) => !phaseId || entry.phase_id === phaseId);

  async function save(event: React.FormEvent) {
    event.preventDefault();
    if (saving || !note.trim()) return;
    setSaving(true);
    try {
      await api(path, { body: { phase_id: phaseId, result, note } });
      setNote("");
      await mutate();
      toast.success(t("Ergebnis gespeichert","Result saved"));
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("Speichern fehlgeschlagen","Could not save result"));
    } finally {
      setSaving(false);
    }
  }

  return (
    <Card className="grid gap-5 p-5">
      <header>
        <h2 className="text-xl font-semibold">{t("AladinOutreach · Kampagnenverlauf","AladinOutreach · Campaign history")}</h2>
        <p className="mt-1 text-sm text-muted-foreground">{history.firms} {t("Unternehmen","companies")} · {history.recipients} {t("Empfänger","recipients")} · {history.activity.length} {t("historische Ereignisse","historical events")}</p>
      </header>
      <dl className="grid grid-cols-2 gap-3 md:grid-cols-5">
        {[...metrics.map(([key, de, en]) => [t(de,en), history.metrics[key] ?? 0] as const), [t("Versandstatus offen","Delivery status pending"), history.unknown] as const].map(([label, count]) => (
          <div key={label} className="rounded-lg border p-3">
            <dt className="text-xs text-muted-foreground">{label}</dt>
            <dd className="mt-1 text-xl font-semibold tabular-nums">{count}</dd>
          </div>
        ))}
      </dl>
      <section>
        <h3 className="mb-2 text-sm font-semibold">{t("Kampagnenschritte","Campaign steps")}</h3>
        <div className="flex flex-wrap gap-2" role="group" aria-label={t("Kampagnentage","Campaign days")}>
          <button type="button" aria-pressed={!phaseId} onClick={() => setPhaseId(null)} className={cn("rounded-lg border px-3 py-2 text-left text-sm", !phaseId && "border-brand-500 bg-brand-50")}>
            {t("Alle Tage","All days")}
          </button>
          {history.phases.map((entry) => (
            <button type="button" aria-pressed={phaseId === entry.id} key={entry.id} onClick={() => setPhaseId(entry.id)} className={cn("rounded-lg border px-3 py-2 text-left text-sm", phaseId === entry.id && "border-brand-500 bg-brand-50")}>
              <span className="block font-medium">{phaseLabel(entry)}{entry.channel ? ` · ${entry.channel}` : ""}</span>
              <span className="block text-xs text-muted-foreground">{entry.date ? `${dateLabel(entry.date, true)} · ` : ""}{entry.accepted} {t("angenommen","accepted")} · {entry.activityCount} {t("Ereignisse","events")}</span>
            </button>
          ))}
        </div>
        {phase?.besprocheneAktion && <p className="mt-2 text-sm text-muted-foreground">{phase.besprocheneAktion}</p>}
      </section>
      <form className="grid gap-2 lg:grid-cols-[12rem_1fr_auto] lg:items-end" onSubmit={(event) => void save(event)}>
        <label className="grid gap-1 text-sm">
          {t("Ergebnisart","Result type")}
          <select value={result} onChange={(event) => setResult(event.target.value as keyof typeof resultTypes)} className="h-10 rounded-md border bg-background px-2">
            {Object.entries(resultLabels).map(([key, label]) => <option value={key} key={key}>{label}</option>)}
          </select>
        </label>
        <label className="grid gap-1 text-sm">
          {phase ? `${t("Ergebnis für","Result for")} ${phaseLabel(phase)}` : t("Ergebnis für die Kampagne","Result for the campaign")}
          <textarea required maxLength={2000} rows={2} value={note} onChange={(event) => setNote(event.target.value)} className="min-w-0 rounded-md border bg-background px-2 py-1" />
        </label>
        <Button type="submit" loading={saving} disabled={!note.trim()}>{t("Ergebnis speichern","Save result")}</Button>
      </form>
      {filteredResults.length > 0 && (
        <ul className="divide-y rounded-lg border" aria-label={t("Erfasste Ergebnisse","Recorded results")}>
          {filteredResults.map((entry) => (
            <li key={entry.id} className="px-3 py-2 text-sm">
              <span className="font-medium">{resultLabels[entry.result]}</span>
              <span className="ml-2 text-xs text-muted-foreground">{dateLabel(entry.created_at)}</span>
              <p className="whitespace-pre-wrap break-words">{entry.note}</p>
            </li>
          ))}
        </ul>
      )}
      <details className="rounded-lg border p-3">
        <summary className="cursor-pointer text-sm font-medium">{t("Historische Ereignisse","Historical events")} ({filteredActivity.length})</summary>
        <div className="mt-3 max-h-80 overflow-auto">
          <table className="w-full text-left text-sm">
            <thead className="bg-background"><tr><th>{t("Zeitpunkt","Time")}</th><th>{t("Ereignis","Event")}</th><th>{t("Empfänger","Recipient")}</th></tr></thead>
            <tbody className="divide-y">
              {filteredActivity.map((entry) => (
                <tr key={entry.event_id} className="align-top">
                  <td className="py-1 pr-3 whitespace-nowrap">{dateLabel(entry.occurred_at)}</td>
                  <td className="py-1 pr-3">{eventLabels[entry.event_kind] ?? entry.event_kind}</td>
                  <td className="py-1">{entry.recipient_email ?? "–"}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </details>
      <details className="rounded-lg border p-3">
        <summary className="cursor-pointer text-sm font-medium">{t("Kampagnen-PDFs","Campaign PDFs")} ({filteredDocuments.length})</summary>
        <ul className="mt-3 max-h-64 space-y-1 overflow-auto text-sm">
          {filteredDocuments.map((entry) => <li key={entry.id}><a className="underline" href={`/api${path}/documents/${entry.id}`}>{entry.filename}</a></li>)}
        </ul>
      </details>
    </Card>
  );
}
