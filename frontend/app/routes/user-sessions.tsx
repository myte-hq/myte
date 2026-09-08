import type { Route } from "./+types/user-sessions";
import { useLoaderData, useParams} from "react-router";
import ProtectedRoute from "~/components/ProtectedRoute"
import ProfileSideBar from "~/components/profile/ProfileSideBar";
import SessionCardHolder from "~/components/profile/SessionCardHolder";
import { supabase } from "~/library/supabase";

export function meta({ }: Route.MetaArgs) {
  return [
    { title: "Myte" },
    { name: "description", content: "Myte profile" },
  ];
}

const placeholderSessions = [
    {
        id: "2fccf9b8-76d8-4098-ae57-5f14c30696f9",
        title: "Sonic løber en tur",
        image: "https://unsplash.it/800/500",
        description: "lorem ipsum ihihihi hihihih ihihihii iihihihih iihihihihihhii hihii ihi hihihi hiihhi",
        color: "blue",
        character: "Katja Kaj"
    }, 
    {
        id: "5cc822cd-4c43-4525-97e7-1db6c610aea6",
        title: "Mario hygger sig stadig",
        image: "https://unsplash.it/800/501",
        description: "lorem ipsum ihihihi hihihih ihihihii iihihihih iihihihihihhii hihii ihi hihihi hiihhi",
        color: "red",
        character: "Bente Bent"
    }, 
    {
        id: "ae0ff705-ad85-4672-88cd-c7d8f000f128",
        title: "Shrek på tur",
        image: "https://unsplash.it/800/502",
        description: "lorem ipsum ihihihi hihihih ihihihii iihihihih iihihihihihhii hihii ihi hihihi hiihhi",
        color: "yellow",
        character: "Katja Kaj"
    }, 
    {
        id: "d107a096-3697-49d1-9387-a107937990fa",
        title: "Det vilde eventyr",
        image: "https://unsplash.it/800/503",
        description: "lorem ipsum ihihihi hihihih ihihihii iihihihih iihihihihihhii hihii ihi hihihi hiihhi",
        color: "purple",
        character: "Bente Bent"
    }, 
    {
        id: "f5a015a2-a5fc-4a6c-8818-f667d57ad846",
        title: "Master chief goes to the market",
        image: "https://unsplash.it/800/504",
        description: "lorem ipsum ihihihi hihihih ihihihii iihihihih iihihihihihhii hihii ihi hihihi hiihhi",
        color: "green",
        character: "Katja Kaj"
    }, 
    {
        id: "feb9eea7-e318-43e3-88ba-a1290bc89851",
        title: "Steve miner løs",
        image: "https://unsplash.it/800/505",
        description: "lorem ipsum ihihihi hihihih ihihihii iihihihih iihihihihihhii hihii ihi hihihi hiihhi",
        color: "black",
        character: "Bente Bent"
    }, 
    
]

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
    const { sessions } = useLoaderData<typeof clientLoader>();

    return (
        <ProtectedRoute>
            <section className="h-full flex">
                <ProfileSideBar activeSection="sessions" userId={id}/>
                <section className="flex flex-col w-4/5">
                    <h1 className="text-center text-5xl mt-20">Choose your session!</h1>
                    <SessionCardHolder sessions={sessions} hover={true}/>
                </section>
            </section>
        </ProtectedRoute>
    )
}