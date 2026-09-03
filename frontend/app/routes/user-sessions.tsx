import type { Route } from "./+types/user-sessions";
import { useParams} from "react-router";
import ProtectedRoute from "~/components/ProtectedRoute"
import ProfileSideBar from "~/components/profile/ProfileSideBar";
import SessionCardHolder from "~/components/profile/SessionCardHolder";

export function meta({ }: Route.MetaArgs) {
  return [
    { title: "Myte" },
    { name: "description", content: "Myte profile" },
  ];
}

const placeholderSessions = [
    {
        id: "d107a096-3697-49d1-9387-a107937990fa",
        title: "sonic hygger",
        image: "https://unsplash.it/800/500",
        description: "lorem ipsum ihihihi hihihih ihihihii iihihihih iihihihihihhii hihii ihi hihihi hiihhi",
        color: "blue",
        character: "Katja Kaj"
    }, 
    {
        id: "d107a096-3697-49d1-9387-a107937990fa",
        title: "Mario giver den gas",
        image: "https://unsplash.it/800/500",
        description: "lorem ipsum ihihihi hihihih ihihihii iihihihih iihihihihihhii hihii ihi hihihi hiihhi",
        color: "red",
        character: "Bente Bent"
    }, 
    {
        id: "d107a096-3697-49d1-9387-a107937990fa",
        title: "sonic hygger",
        image: "https://unsplash.it/800/500",
        description: "lorem ipsum ihihihi hihihih ihihihii iihihihih iihihihihihhii hihii ihi hihihi hiihhi",
        color: "yellow",
        character: "Katja Kaj"
    }, 
    {
        id: "d107a096-3697-49d1-9387-a107937990fa",
        title: "Mario giver den gas",
        image: "https://unsplash.it/800/500",
        description: "lorem ipsum ihihihi hihihih ihihihii iihihihih iihihihihihhii hihii ihi hihihi hiihhi",
        color: "purple",
        character: "Bente Bent"
    }, 
    {
        id: "d107a096-3697-49d1-9387-a107937990fa",
        title: "sonic hygger",
        image: "https://unsplash.it/800/500",
        description: "lorem ipsum ihihihi hihihih ihihihii iihihihih iihihihihihhii hihii ihi hihihi hiihhi",
        color: "green",
        character: "Katja Kaj"
    }, 
    {
        id: "d107a096-3697-49d1-9387-a107937990fa",
        title: "Mario giver den gas",
        image: "https://unsplash.it/800/500",
        description: "lorem ipsum ihihihi hihihih ihihihii iihihihih iihihihihihhii hihii ihi hihihi hiihhi",
        color: "black",
        character: "Bente Bent"
    }, 
    
]

export default function UserSessions () {
    const { id } = useParams();

    return (
        <ProtectedRoute>
            <section className="h-full flex">
                <ProfileSideBar activeSection="sessions" userId={id}/>
                <section className="flex flex-col w-4/5">
                    <h1 className="text-center text-5xl mt-20">Choose your session!</h1>
                    <SessionCardHolder sessions={placeholderSessions} hover={true}/>
                </section>
            </section>
        </ProtectedRoute>
    )
}