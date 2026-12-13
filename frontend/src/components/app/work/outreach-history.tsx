"use client";

import { useState } from "react";
import useSWR from "swr";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Card } from "@/components/ui/misc";
import { fetcher } from "@/hooks/use-me";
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
  ["accepted", "Vom Anbieter angenommen"],
  ["delivered", "Zugestellt"],
  ["opened", "E-Mails mit Öffnung"],
  ["clicked", "E-Mails mit Klick"],
] as const;
const resultTypes = { note: "Notiz", reply: "Antwort", interested: "Interesse", declined: "Absage", appointment: "Termin" };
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

function phaseLabel(phase: Phase) {
  return phase.dayOffset == null ? phase.zeitpunkt || "Schritt" : `Tag ${phase.dayOffset}`;
}

export function OutreachHistory({ segmentId }: { segmentId: string }) {
  const path = `/segments/${segmentId}/outreach-history`;
  const { data, error, mutate } = useSWR<Archive | null>(path, fetcher);
  const [phaseId, setPhaseId] = useState<string | null>(null);
  const [result, setResult] = useState<keyof typeof resultTypes>("note");
  const [note, setNote] = useState("");
  const [saving, setSaving] = useState(false);

  if (error) return <Card className="p-4">Der AladinOutreach-Verlauf konnte nicht geladen werden. <Button type="button" variant="ghost" onClick={() => void mutate()}>Erneut laden</Button></Card>;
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
      toast.success("Ergebnis gespeichert");
    } catch (error) {
      toast.error(error instanceof Error ? error.message : "Speichern fehlgeschlagen");
    } finally {
      setSaving(false);
    }
  }

  return (
    <Card className="grid gap-5 p-5">
      <header>
        <h2 className="text-xl font-semibold">AladinOutreach · Kampagnenverlauf</h2>
        <p className="mt-1 text-sm text-muted-foreground">{history.firms} Unternehmen · {history.recipients} Empfänger · {history.activity.length} historische Ereignisse</p>
      </header>
      <dl className="grid grid-cols-2 gap-3 md:grid-cols-5">
        {[...metrics.map(([key, label]) => [label, history.metrics[key] ?? 0] as const), ["Versandstatus offen", history.unknown] as const].map(([label, count]) => (
          <div key={label} className="rounded-lg border p-3">
            <dt className="text-xs text-muted-foreground">{label}</dt>
            <dd className="mt-1 text-xl font-semibold tabular-nums">{count}</dd>
          </div>
        ))}
      </dl>
      <section>
        <h3 className="mb-2 text-sm font-semibold">Kampagnenpipeline</h3>
        <div className="flex flex-wrap gap-2" role="group" aria-label="Kampagnentage">
          <button type="button" aria-pressed={!phaseId} onClick={() => setPhaseId(null)} className={cn("rounded-lg border px-3 py-2 text-left text-sm", !phaseId && "border-brand-500 bg-brand-50")}>
            Alle Tage
          </button>
          {history.phases.map((entry) => (
            <button type="button" aria-pressed={phaseId === entry.id} key={entry.id} onClick={() => setPhaseId(entry.id)} className={cn("rounded-lg border px-3 py-2 text-left text-sm", phaseId === entry.id && "border-brand-500 bg-brand-50")}>
              <span className="block font-medium">{phaseLabel(entry)}{entry.channel ? ` · ${entry.channel}` : ""}</span>
              <span className="block text-xs text-muted-foreground">{entry.date ? `${dateLabel(entry.date, true)} · ` : ""}{entry.accepted} angenommen · {entry.activityCount} Ereignisse</span>
            </button>
          ))}
        </div>
        {phase?.besprocheneAktion && <p className="mt-2 text-sm text-muted-foreground">{phase.besprocheneAktion}</p>}
      </section>
      <form className="grid gap-2 lg:grid-cols-[12rem_1fr_auto] lg:items-end" onSubmit={(event) => void save(event)}>
        <label className="grid gap-1 text-sm">
          Ergebnisart
          <select value={result} onChange={(event) => setResult(event.target.value as keyof typeof resultTypes)} className="h-10 rounded-md border bg-background px-2">
            {Object.entries(resultTypes).map(([key, label]) => <option value={key} key={key}>{label}</option>)}
          </select>
        </label>
        <label className="grid gap-1 text-sm">
          {phase ? `Ergebnis für ${phaseLabel(phase)}` : "Ergebnis für die Kampagne"}
          <textarea required maxLength={2000} rows={2} value={note} onChange={(event) => setNote(event.target.value)} className="min-w-0 rounded-md border bg-background px-2 py-1" />
        </label>
        <Button type="submit" loading={saving} disabled={!note.trim()}>Ergebnis speichern</Button>
      </form>
      {filteredResults.length > 0 && (
        <ul className="divide-y rounded-lg border" aria-label="Erfasste Ergebnisse">
          {filteredResults.map((entry) => (
            <li key={entry.id} className="px-3 py-2 text-sm">
              <span className="font-medium">{resultTypes[entry.result]}</span>
              <span className="ml-2 text-xs text-muted-foreground">{dateLabel(entry.created_at)}</span>
              <p className="whitespace-pre-wrap break-words">{entry.note}</p>
            </li>
          ))}
        </ul>
      )}
      <details className="rounded-lg border p-3">
        <summary className="cursor-pointer text-sm font-medium">Historische Ereignisse ({filteredActivity.length})</summary>
        <div className="mt-3 max-h-80 overflow-auto">
          <table className="w-full text-left text-sm">
            <thead className="bg-background"><tr><th>Zeitpunkt</th><th>Ereignis</th><th>Empfänger</th></tr></thead>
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
        <summary className="cursor-pointer text-sm font-medium">Kampagnen-PDFs ({filteredDocuments.length})</summary>
        <ul className="mt-3 max-h-64 space-y-1 overflow-auto text-sm">
          {filteredDocuments.map((entry) => <li key={entry.id}><a className="underline" href={`/api${path}/documents/${entry.id}`}>{entry.filename}</a></li>)}
        </ul>
      </details>
    </Card>
  );
}
