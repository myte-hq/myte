import type { Route } from "./+types/user-characters";
import { useParams} from "react-router";
import ProtectedRoute from "~/components/ProtectedRoute"
import ProfileSideBar from "~/components/profile/ProfileSideBar";
import CharacterBadge from "~/components/profile/CharacterBadge";

export function meta({ }: Route.MetaArgs) {
  return [
    { title: "Myte" },
    { name: "description", content: "Myte profile" },
  ];
}

const PlaceholderChar =
    {
        id: "a9cf5869-93c0-4b91-88a6-ad7c5157e175",
        character_id: "Klappe Klaus",
        image: "/wizard-full.svg",
    }

export default function UserCharacters () {
    const { id } = useParams();

    return (
        <ProtectedRoute>
            <section className="h-full flex">
                <ProfileSideBar activeSection="characters" userId={id}/>
                    <section className="flex flex-col justify-center items-center w-4/5 mt-2">
                        <div className="flex gap-6">
                            <CharacterBadge character={PlaceholderChar} />
                            <CharacterBadge character={PlaceholderChar} />
                            <CharacterBadge character={PlaceholderChar} />
                            <CharacterBadge character={PlaceholderChar} />
                        </div>
                        <section className="flex flex-col justify-center items-center h-full gap-4 w-4/5">
                            <div className=" flex flex-col text-center">
                                <h1 className="text-4xl">Characterlist for user med id:</h1>
                                <p className="text-4xl">{id}</p>
                            </div>
                        </section>
                    </section>
            </section>
        </ProtectedRoute>
    )
}