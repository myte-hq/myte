import type { Route } from "./+types/user-sessions";
import { useLoaderData, useParams} from "react-router";
import ProfileSideBar from "~/components/profile/ProfileSideBar";
import SessionCardHolder from "~/components/profile/SessionCardHolder";
import { useState } from "react";
import type { Session } from "~/components/profile/SessionCardHolder";
import { API_BASE } from "~/env";


export function meta({ }: Route.MetaArgs) {
  return [
    { title: "Myte" },
    { name: "description", content: "Myte profile" },
  ];
}

export async function loader() {

  const response = await fetch(`${API_BASE}/sessions`);

   if (!response.ok) {
    throw new Response("Failed to load session", { status: response.status });
  }

  const body = await response.json();

  return {
    sessions: body.sessions ?? [],
  };
}

export default function UserSessions () {
    const { id } = useParams();
    const { sessions: loadedSessions } = useLoaderData<typeof loader>()

    const [sessions, setSessions] = useState<Session[]>(loadedSessions);

    const [selectedSession, setSelectedSession] = useState<Session | null>(null);
    

    return (
          <section className="h-full flex">
              <ProfileSideBar activeSection="sessions" userId={id}/>
              <section className="flex flex-col w-4/5">
                  <h1 className="text-center text-5xl mt-20">Choose your session!</h1>
                  <h3 className="italic text-center text-2xl m-2">Interact with a card</h3>
                  <SessionCardHolder
                    sessions={sessions}
                    selectedSessionId={selectedSession?.id ?? null}
                    onSessionClick={(session) => setSelectedSession(session)}
                    onSessionUpdated={(updatedSession) => {
                      setSessions((prev) =>
                        prev.map((s) =>
                          s.id === updatedSession.id
                            ? updatedSession
                            : s
                        )
                      );
                    }}
                    isLink={false}
                    showAddSession={true}
                  />
              </section>
          </section>
    )
}