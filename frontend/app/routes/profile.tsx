import type { Route } from "./+types/profile";
import { useParams, useLoaderData } from "react-router";
import ProtectedRoute from "~/components/ProtectedRoute";
import ProfileSideBar from "~/components/profile/ProfileSideBar";
import SessionCardHolder from "~/components/profile/SessionCardHolder";
import { supabase } from "~/library/supabase";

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

  const [userRes, sessionRes] = await Promise.all([
    fetch(`${base}/users/${id}`, {headers}),
    fetch(`${base}/sessions`, {headers}),
  ])

  if (!userRes.ok) {
    throw new Response("Failed to load user", { status: userRes.status });
  }

   if (!sessionRes.ok) {
    throw new Response("Failed to load session", { status: sessionRes.status });
  }

  const userBody = await userRes.json();
  const sessionBody = await sessionRes.json();

  return {
    first_name: userBody.user?.[0]?.first_name ?? null,
    last_name: userBody.user?.[0]?.last_name ?? null,
    username: userBody.user?.[0]?.username ?? null,
    sessions: sessionBody.sessions ?? [],
  };
}

export default function Profile() {
  const { id } = useParams();
  const { first_name, last_name, username, sessions } = useLoaderData<typeof clientLoader>();

  return (
    <ProtectedRoute>
      <section className="h-full flex">
        <ProfileSideBar activeSection="overview" userId={id}/>
        <section className="flex flex-col w-4/5 px-8 my-8">
          <div className="flex gap-8 h-1/4">
            <div className=" border-6 border-[#D2EBD2] rounded-full px-10 overflow-hidden ">
                <img src="/wizard-full.svg" alt=""/>
            </div>
            <div className="flex flex-col text-2xl justify-center gap-4">
              <p className="text-6xl">{username}</p>
              <p className="text-3xl">{first_name} {last_name}</p>
            </div>
          </div>
          <div className="flex">
            <section className="flex flex-col w-1/3 items-center">
              <h2 className="text-4xl text-center pt-10">Your last session</h2>
              <SessionCardHolder 
                sessions={sessions.length > 0 ? [sessions[0]] : []} 
                isLink={true} 
                showAddSession={false}
                />
            </section>
            <section className="flex w-2/3 h-full items-center justify-items-center">
              <h2 className="text-4xl">Placeholder til vi ved hvad der skal være her</h2>
            </section>
          </div>
        </section>
      </section>
    </ProtectedRoute>
  )
}