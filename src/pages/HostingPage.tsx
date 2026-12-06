import { Cloud, ExternalLink, Server } from "lucide-react";
import { api } from "../api";
import { Badge, Button, Card, SectionHeader } from "../components/ui";
import { useLauncher } from "../store";

const services = [
  {
    id: "aternos" as const,
    name: "Aternos",
    tagline: "Free, ad-supported hosting",
    body: "Aternos has no public API, so the panel opens their site in its own window where you log in as usual. Your free server stays free.",
    url: "https://aternos.org/go/",
    badge: "free",
    tone: "good" as const,
  },
  {
    id: "exaroton" as const,
    name: "Exaroton",
    tagline: "Pay-per-minute servers",
    body: "Exaroton runs servers only while people play. The panel opens their dashboard; credits and starting/stopping happen there.",
    url: "https://exaroton.com/dashboard",
    badge: "paid",
    tone: "gold" as const,
  },
];

export function HostingPage() {
  const toast = useLauncher((s) => s.toast);

  return (
    <div className="mx-auto max-w-[1000px]">
      <SectionHeader
        title="Server hosting"
        subtitle="Two options, both handled in their own panel windows."
      />

      <div className="grid grid-cols-2 gap-4">
        {services.map((service) => (
          <Card key={service.id} className="flex flex-col p-5">
            <div className="flex items-start justify-between">
              <div className="flex items-center gap-2.5">
                <span className="flex h-10 w-10 items-center justify-center rounded-lg bg-[#22232C]">
                  {service.id === "aternos" ? (
                    <Server size={17} className="text-accent" />
                  ) : (
                    <Cloud size={17} className="text-accent" />
                  )}
                </span>
                <div>
                  <p className="text-[15px] font-medium text-ink">{service.name}</p>
                  <p className="text-[11px] text-dim">{service.tagline}</p>
                </div>
              </div>
              <Badge tone={service.tone}>{service.badge}</Badge>
            </div>

            <p className="mt-3 flex-1 text-[12px] leading-relaxed text-soft">{service.body}</p>

            <Button
              variant="primary"
              className="mt-4"
              onClick={async () => {
                try {
                  await api.openHosting(service.id);
                } catch (error) {
                  toast(String(error), "error");
                }
              }}
            >
              Open {service.name} panel
            </Button>
            <button
              className="mt-2 flex items-center justify-center gap-1 text-[11px] text-dim hover:text-accent"
              onClick={() => void api.openUrl(service.url)}
            >
              <ExternalLink size={11} /> open in browser instead
            </button>
          </Card>
        ))}
      </div>

      <p className="mt-5 rounded-lg border border-[#22232C] bg-[#13141A] px-3 py-2.5 text-[11px] leading-relaxed text-dim">
        Panels reuse the same embedded browser as the rest of the launcher, so logins persist between
        launches. Nothing is sent to us: the pages talk to Aternos/Exaroton directly.
      </p>
    </div>
  );
}
