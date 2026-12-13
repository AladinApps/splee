"use client";

import { useState } from "react";
import useSWR from "swr";
import { toast } from "sonner";
import { fetcher } from "@/hooks/use-me";
import { api } from "@/lib/api";
import { Button } from "@/components/ui/button";
import { toastError } from "./states";

type Channel = "email" | "linkedin" | "phone";
type Permission = { allowed: boolean; basis: string };
type Profile = { tags: string[]; fields: Record<string, unknown>; contact_channels: Partial<Record<Channel, Permission>> };
const channels: [Channel,string][] = [["email","E-Mail"],["linkedin","LinkedIn"],["phone","Telefon"]];
const input = "w-full rounded-md border bg-background p-2 text-sm";

export function CrmProfile({ leadId }: { leadId: string }) {
  const path = `/leads/${leadId}/crm-profile`;
  const { data: saved, mutate } = useSWR<Profile>(path,fetcher);
  const [draft,setDraft] = useState<Profile | null>(null);
  const [field,setField] = useState("");
  const [value,setValue] = useState("");
  const [busy,setBusy] = useState(false);
  const profile=draft ?? saved;
  if (!profile) return null;
  async function save(next:Profile) {
    setBusy(true);
    try {
      const row = await api<Profile>(path,{method:"PUT",body:next});
      await mutate(row,{revalidate:false});
      setDraft(null);
      toast.success("Leadprofil gespeichert");
    } catch (error) { toastError(error); }
    finally { setBusy(false); }
  }
  function contact(channel:Channel, permission:Permission | undefined) {
    if (!profile) return;
    const updated={...profile.contact_channels};
    if (permission) updated[channel]=permission;
    else delete updated[channel];
    setDraft({...profile,contact_channels:updated});
  }
  return <details className="rounded-lg border p-3">
    <summary className="cursor-pointer font-medium">Tags, Felder und Kontaktkanäle</summary>
    <div className="mt-3 grid gap-3">
      <label className="grid gap-1 text-sm">Tags durch Komma trennen
        <input className={input} value={profile.tags.join(",")} onChange={event=>setDraft({...profile,tags:event.target.value.split(",")})} />
      </label>
      <dl className="grid gap-2">
        {Object.entries(profile.fields).map(([key,v])=><div key={key} className="flex items-center justify-between gap-2 text-sm">
          <dt className="font-medium">{key}</dt><dd className="min-w-0 flex-1 truncate">{typeof v==="string"?v:JSON.stringify(v)}</dd>
          <Button size="sm" type="button" variant="ghost" onClick={()=>{const fields={...profile.fields};delete fields[key];setDraft({...profile,fields});}}>Entfernen</Button>
        </div>)}
      </dl>
      <div className="flex flex-wrap gap-2">
        <input aria-label="Feldname" placeholder="Feldname" className={`${input} min-w-32 flex-1`} value={field} onChange={e=>setField(e.target.value)} />
        <input aria-label="Feldwert" placeholder="Wert" className={`${input} min-w-32 flex-1`} value={value} onChange={e=>setValue(e.target.value)} />
        <Button type="button" variant="outline" disabled={!field.trim()} onClick={()=>{setDraft({...profile,fields:{...profile.fields,[field.trim()]:value}});setField("");setValue("");}}>Feld setzen</Button>
      </div>
      {channels.map(([key,label])=>{
        const permission=profile.contact_channels[key];
        return <div key={key} className="grid gap-1 sm:grid-cols-2">
          <label className="grid gap-1 text-sm">{label}
            <select className={input} value={permission ? String(permission.allowed) : ""} onChange={e=>contact(key,e.target.value ? {allowed:e.target.value==="true",basis:permission?.basis ?? ""} : undefined)}>
              <option value="">Offen</option><option value="true">Zulässig</option><option value="false">Gesperrt</option>
            </select>
          </label>
          {permission && <label className="grid gap-1 text-sm">Grundlage
            <input maxLength={1000} className={input} value={permission.basis} onChange={e=>contact(key,{...permission,basis:e.target.value})} />
          </label>}
        </div>;
      })}
      <Button type="button" className="justify-self-start" loading={busy} disabled={!draft} onClick={()=>void save({...profile,tags:profile.tags.map(t=>t.trim()).filter(Boolean)})}>Profil speichern</Button>
    </div>
  </details>;
}
