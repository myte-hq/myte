import type { Route } from "./+types/user-characters";
import { useLoaderData, useParams} from "react-router";
import ProtectedRoute from "~/components/ProtectedRoute"
import ProfileSideBar from "~/components/profile/ProfileSideBar";
import CharacterBadgeHolder from "~/components/profile/CharacterBadgeHolder";
import { supabase } from "~/library/supabase";
import { useState } from "react";

export function meta({ }: Route.MetaArgs) {
  return [
    { title: "Myte" },
    { name: "description", content: "Myte profile" },
  ];
}

type Character = {
    id: string;
    character_id: string | null;
    image: string | null;
    title: string;
    content: string;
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

  console.log(sessionBody)

  return {
    sessions: sessionBody.sessions ?? [],
  };
}

export default function UserCharacters () {
    const { id } = useParams();
    const { sessions } = useLoaderData<typeof clientLoader>();
    const [ selectedCharacter, setSelectedCharacter] = useState<Character | null>(null);

    return (
        <ProtectedRoute>
            <section className="h-full flex">
                <ProfileSideBar activeSection="characters" userId={id}/>
                <section className="flex flex-col items-center w-4/5 mt-2">
                    <CharacterBadgeHolder 
                        characters={sessions} 
                        onCharacterClick={(character) => setSelectedCharacter(character)}
                    />
                    {selectedCharacter && (
                        <section className="flex gap-4">
                            <img src={selectedCharacter.image ?? "/wizard-full.svg"} alt="" />
                            {/* <section className="flex flex-col">
                                <div className="flex items-center justify-evenly gap-4">
                                    <h1 className="text-4xl">Character Name:</h1>
                                    <p className="text-3xl"> {selectedCharacter.character_id}</p>
                                </div>
                                <div className="flex items-center justify-evenly gap-4">
                                    <h1 className="text-4xl">Session Name:</h1>
                                    <p className="text-3xl"> {selectedCharacter.title}</p>
                                </div>
                            </section> */}
                            <section className="grid grid-cols-[max-content_1fr] items-center gap-x-6 gap-y-3">
                                <h2 className="text-4xl">Character Name:</h2>
                                <p className="text-3xl">{selectedCharacter.character_id}</p>

                                <h2 className="text-4xl">Session Name:</h2>
                                <p className="text-3xl">{selectedCharacter.title}</p>

                                <h2 className="text-4xl">Session description:</h2>
                                <p className="text-3xl">{selectedCharacter.content}</p>
                            </section>
                        </section>  
                    )}
                </section>
            </section>
        </ProtectedRoute>
    )
}