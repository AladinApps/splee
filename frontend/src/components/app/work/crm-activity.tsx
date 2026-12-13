"use client";

import useSWR from "swr";
import { fetcher } from "@/hooks/use-me";
import { useAppLanguage } from "@/hooks/use-app-language";
import { LoadError } from "./states";

type Activity = { id: string; lead_id: string; lead_name: string; kind: string; title: string; result: string; at: string };
const labels: Record<string, string> = { email: "E-Mail", call: "Anruf", linkedin: "LinkedIn", meeting: "Termin", reminder: "Wiedervorlage", workflow: "Workflow", deal: "Verkaufschance" };
const englishLabels: Record<string, string> = { email: "Email", call: "Call", linkedin: "LinkedIn", meeting: "Meeting", reminder: "Reminder", workflow: "Workflow", deal: "Deal" };

export function CrmActivity({ id, company, onLead }: { id: string; company?: boolean; onLead?: (id: string) => void }) {
  const { t, english } = useAppLanguage();
  const date = new Intl.DateTimeFormat(english ? "en-GB" : "de-DE", { dateStyle: "medium", timeStyle: "short", timeZone: "Europe/Berlin" });
  const { data, error, mutate } = useSWR<Activity[]>(`/${company ? "companies" : "leads"}/${id}/activity`, fetcher);
  if (error) return <LoadError error={error} retry={() => void mutate()} />;
  if (!data) return <p className="text-sm text-muted-foreground">{t("Aktivitäten werden geladen …","Loading activity …")}</p>;
  if (!data.length) return <p className="text-sm text-muted-foreground">{t("Noch keine Aktivitäten.","No activity yet.")}</p>;
  return <ol className="divide-y">
    {data.map(event => <li key={event.id} className="grid gap-1 py-2 text-sm sm:grid-cols-[10rem_1fr]">
      <time dateTime={event.at} className="text-muted-foreground">{date.format(new Date(event.at))}</time>
      <div>
        <p><span className="font-medium">{(english ? englishLabels : labels)[event.kind] ?? event.kind}</span>{event.title && ` · ${event.title}`}</p>
        <p className="text-xs text-muted-foreground">{event.result}
          {company && event.lead_name && onLead && <button type="button" className="ml-2 underline" onClick={() => onLead(event.lead_id)}>{event.lead_name}</button>}
        </p>
      </div>
    </li>)}
  </ol>;
}
