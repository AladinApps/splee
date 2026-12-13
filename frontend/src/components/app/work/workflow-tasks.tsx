"use client";

import { useEffect, useState } from "react";
import useSWR from "swr";
import { toast } from "sonner";
import { fetcher } from "@/hooks/use-me";
import { useAppLanguage } from "@/hooks/use-app-language";
import { api } from "@/lib/api";
import { Button } from "@/components/ui/button";
import { Card } from "@/components/ui/misc";
import { LoadError, toastError } from "./states";

export type WorkflowTask = {
  id: string;
  project_id: string;
  segment_id: string;
  lead_name: string;
  linkedin_url: string;
  phone: string;
  kind: string;
  title: string;
  body: string;
  due_at: string;
  completed_at: string | null;
  outcome: string | null;
  note: string;
  actionable: boolean;
  requires_reply: boolean;
};

const outcomes = [
  ["done", "Erledigt", "Done"], ["skipped", "Übersprungen", "Skipped"], ["connected", "Kontakt hergestellt", "Connected"],
  ["unreachable", "Nicht erreicht", "Unreachable"], ["positive", "Interesse", "Interested"], ["negative", "Absage", "Declined"],
  ["out_of_office", "Abwesend", "Out of office"], ["no_reply", "Keine Antwort", "No reply"], ["appointment", "Termin vereinbart", "Appointment booked"],
];

export function WorkflowTasks({ segmentId, onComplete }: { segmentId?: string; onComplete?: () => void }) {
  const { english } = useAppLanguage();
  const key = segmentId ? `/segments/${segmentId}/workflow/tasks` : "/workflow-tasks";
  const { data: tasks, error, mutate } = useSWR<WorkflowTask[]>(key, fetcher, { refreshInterval: 30000 });
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const timer = window.setInterval(() => setNow(Date.now()), 30_000);
    return () => window.clearInterval(timer);
  }, []);
  if (error) return <Card className="p-3"><LoadError error={error} retry={() => void mutate()} /></Card>;
  if (!tasks?.length) return null;
  return (
    <Card className="space-y-3 p-4">
      <h2 className="font-semibold">{english ? "Campaign tasks" : "Kampagnenaufgaben"}</h2>
      <ul className="divide-y">
        {tasks.map((task) => <TaskItem key={task.id} task={task} english={english} now={now} saved={() => {
          void mutate();
          onComplete?.();
        }} />)}
      </ul>
    </Card>
  );
}

function TaskItem({ task, english, now, saved }: { task: WorkflowTask; english: boolean; now: number; saved: () => void }) {
  const [outcome, setOutcome] = useState(task.requires_reply ? "" : "done");
  const [note, setNote] = useState("");
  const [working, setWorking] = useState(false);
  const due = new Date(task.due_at);
  const overdue = !task.completed_at && due.valueOf() < now;
  async function complete(event: React.FormEvent) {
    event.preventDefault();
    setWorking(true);
    try {
      await api(`/workflow-tasks/${task.id}/complete`, { body: { outcome, note } });
      toast.success(english ? "Result saved" : "Ergebnis gespeichert");
      saved();
    } catch (error) { toastError(error); }
    finally { setWorking(false); }
  }
  return (
    <li className="space-y-2 py-3">
      <div className="flex flex-wrap justify-between gap-2 text-sm">
        <p><strong>{task.title}</strong> · {task.lead_name}</p>
        <span className={overdue ? "text-danger" : "text-muted-foreground"}>
          {overdue && (english ? "Overdue · " : "Überfällig · ")}
          {new Intl.DateTimeFormat(english ? "en-GB" : "de-DE", { dateStyle: "short", timeStyle: "short", timeZone: "Europe/Berlin" }).format(due)}
        </span>
      </div>
      {task.body && <p className="whitespace-pre-wrap text-sm text-muted-foreground">{task.body}</p>}
      {task.kind.startsWith("linkedin") && /^https:\/\/(?:[a-z]+\.)?linkedin\.com\//i.test(task.linkedin_url) && (
        <a className="text-sm underline" href={task.linkedin_url} target="_blank" rel="noreferrer">LinkedIn</a>
      )}
      {task.kind === "call" && task.phone && <p className="text-sm">{task.phone}</p>}
      {task.completed_at ? <p className="whitespace-pre-wrap text-sm">{outcomes.find(([key]) => key === task.outcome)?.[english ? 2 : 1]} {task.note}</p> :
        task.actionable && (
          <form onSubmit={(event) => void complete(event)} className="flex flex-wrap items-end gap-2">
            <label className="grid gap-1 text-sm">
              {english ? "Result" : "Ergebnis"}
              <select className="rounded border bg-background p-2" value={outcome} onChange={(event) => setOutcome(event.target.value)}>
                {task.requires_reply && <option value="">{english ? "Choose result" : "Ergebnis auswählen"}</option>}
                {outcomes.filter(([key]) => !task.requires_reply || ["positive", "negative", "out_of_office", "no_reply"].includes(key))
                  .map(([key,de,en]) => <option key={key} value={key}>{english ? en : de}</option>)}
              </select>
            </label>
            <label className="grid min-w-32 flex-1 gap-1 text-sm">
              {english ? "Note" : "Notiz"}
              <input className="rounded border bg-background p-2" value={note} maxLength={5000} onChange={(event) => setNote(event.target.value)} />
            </label>
            <Button type="submit" loading={working} disabled={!outcome}>{english ? "Complete" : "Abschließen"}</Button>
          </form>
        )}
    </li>
  );
}
