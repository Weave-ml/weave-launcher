import { BarChart3, Clock, Timer, Users } from "lucide-react";
import { useMemo } from "react";
import { Card, EmptyState, SectionHeader } from "../components/ui";
import { formatPlaytime, relativeTime, useLauncher } from "../store";

function dayKey(timestamp: number) {
  const date = new Date(timestamp);
  return `${date.getFullYear()}-${date.getMonth() + 1}-${date.getDate()}`;
}

export function StatsPage() {
  const sessions = useLauncher((s) => s.sessions);
  const profiles = useLauncher((s) => s.profiles);

  const stats = useMemo(() => {
    const total = sessions.reduce((sum, s) => sum + s.seconds, 0);
    const longest = sessions.reduce((max, s) => Math.max(max, s.seconds), 0);
    const perProfile = profiles
      .map((profile) => {
        const own = sessions.filter((s) => s.profileId === profile.id);
        return {
          profile,
          seconds: own.reduce((sum, s) => sum + s.seconds, 0) + profile.playtimeSeconds,
          count: own.length,
          last: own.length ? Math.max(...own.map((s) => s.ended)) : profile.lastPlayed,
        };
      })
      .sort((a, b) => b.seconds - a.seconds);

    const days: { label: string; seconds: number }[] = [];
    for (let offset = 13; offset >= 0; offset -= 1) {
      const date = new Date();
      date.setDate(date.getDate() - offset);
      const key = dayKey(date.getTime());
      const seconds = sessions
        .filter((s) => dayKey(s.started) === key)
        .reduce((sum, s) => sum + s.seconds, 0);
      days.push({
        label: date.toLocaleDateString(undefined, { day: "2-digit" }),
        seconds,
      });
    }

    return { total, longest, perProfile, days };
  }, [sessions, profiles]);

  const maxDay = Math.max(1, ...stats.days.map((d) => d.seconds));

  return (
    <div className="mx-auto max-w-[1120px]">
      <SectionHeader
        title="Stats"
        subtitle="Tracked locally while the launcher runs the game. Nothing leaves this computer."
      />

      <div className="grid grid-cols-4 gap-3">
        {[
          { icon: Clock, label: "Total playtime", value: formatPlaytime(stats.total) },
          { icon: Timer, label: "Sessions", value: String(sessions.length) },
          { icon: BarChart3, label: "Longest session", value: formatPlaytime(stats.longest) },
          {
            icon: Users,
            label: "Profiles played",
            value: String(stats.perProfile.filter((p) => p.seconds > 0).length),
          },
        ].map(({ icon: Icon, label, value }) => (
          <Card key={label} className="p-4">
            <div className="flex items-center gap-1.5 text-[11px] uppercase tracking-[0.08em] text-muted">
              <Icon size={12} /> {label}
            </div>
            <p className="mt-2 text-[24px] font-bold leading-none text-ink">{value}</p>
          </Card>
        ))}
      </div>

      <div className="mt-5 grid grid-cols-[1.4fr_1fr] gap-4">
        <Card className="p-4">
          <p className="mb-4 text-[12px] uppercase tracking-[0.08em] text-muted">Last 14 days</p>
          {sessions.length === 0 ? (
            <div className="flex h-[150px] items-center justify-center text-[12px] text-dim">
              No sessions recorded yet.
            </div>
          ) : (
            <div className="flex h-[150px] items-end gap-1.5">
              {stats.days.map((day, index) => (
                <div key={index} className="group flex flex-1 flex-col items-center gap-1.5">
                  <div className="relative flex h-[112px] w-full items-end">
                    <div
                      className="w-full rounded-sm bg-accent/70 transition-colors group-hover:bg-accent"
                      style={{
                        height: `${Math.max(2, (day.seconds / maxDay) * 100)}%`,
                      }}
                      title={formatPlaytime(day.seconds)}
                    />
                  </div>
                  <span className="text-[9px] text-dim">{day.label}</span>
                </div>
              ))}
            </div>
          )}
        </Card>

        <Card className="p-4">
          <p className="mb-3 text-[12px] uppercase tracking-[0.08em] text-muted">Per profile</p>
          {stats.perProfile.length === 0 ? (
            <EmptyState
              icon={<BarChart3 size={18} />}
              title="Nothing yet"
              body="Play once and your time shows up here."
            />
          ) : (
            <div className="space-y-2.5">
              {stats.perProfile.map(({ profile, seconds, count, last }) => (
                <div key={profile.id}>
                  <div className="mb-1 flex items-center justify-between text-[12px]">
                    <span className="truncate text-soft">{profile.name}</span>
                    <span className="text-dim">{formatPlaytime(seconds)}</span>
                  </div>
                  <div className="h-1.5 overflow-hidden rounded-full bg-[#22232C]">
                    <div
                      className="h-full rounded-full bg-accent"
                      style={{
                        width: `${stats.total ? Math.max(3, (seconds / stats.total) * 100) : 0}%`,
                      }}
                    />
                  </div>
                  <p className="mt-1 text-[10px] text-dim">
                    {count} sessions · last {relativeTime(last ?? null)}
                  </p>
                </div>
              ))}
            </div>
          )}
        </Card>
      </div>
    </div>
  );
}
