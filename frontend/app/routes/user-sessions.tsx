import type { Route } from "./+types/user-sessions";
import { useLoaderData, useParams} from "react-router";
import ProtectedRoute from "~/components/ProtectedRoute"
import ProfileSideBar from "~/components/profile/ProfileSideBar";
import SessionCardHolder from "~/components/profile/SessionCardHolder";
import { supabase } from "~/library/supabase";
import { useState } from "react";
import type { Session } from "~/components/profile/SessionCardHolder";


export function meta({ }: Route.MetaArgs) {
  return [
    { title: "Myte" },
    { name: "description", content: "Myte profile" },
  ];
}

export async function clientLoader({ params }: Route.ClientLoaderArgs) {
  const id = params.id;

  if (!id) {
    throw new Response("Missing user id", { status: 400 });
  }

  const base = import.meta.env.VITE_API_BASE || "";

   const {
      data: { session: authSession },
    } = await supabase.auth.getSession();
  
    if (!authSession?.access_token) {
      throw new Response("Unauthorized", { status: 401 });
    }
  
    const headers = {
      Authorization: `Bearer ${authSession.access_token}`,
  };

  const sessionRes = await fetch(`${base}/sessions`, {headers});

   if (!sessionRes.ok) {
    throw new Response("Failed to load session", { status: sessionRes.status });
  }

  const sessionBody = await sessionRes.json();

  return {
    sessions: sessionBody.sessions ?? [],
  };
}

export default function UserSessions () {
    const { id } = useParams();
    const { sessions: loadedSessions } = useLoaderData<typeof clientLoader>();

    const [sessions, setSessions] = useState<Session[]>(loadedSessions);

    const [selectedSession, setSelectedSession] = useState<Session | null>(null);
    

    return (
      <ProtectedRoute>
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
      </ProtectedRoute>
    )
}