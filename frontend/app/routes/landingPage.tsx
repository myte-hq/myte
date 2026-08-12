import type { Route } from "./+types/landingPage";
import ActionButton from "~/components/button/action";

export function meta({ }: Route.MetaArgs) {
  return [
    { title: "Myte" },
    { name: "description", content: "Myte landing page" },
  ];
}

export default function App(){
    return (
    <div className="p-12">
        <section>
            <h1 className="text-7xl">Join Myte today and begin your adventure!</h1>
        </section>
        <section className="flex my-8">
            <div className="bg-panel p-6 flex-row content-center">
                <p className="text-4xl">
                    Say hello to the storyteller wizard! Your friend that will help finish your ideas and write them into a complete world with locations and lore.
                </p>
                <p className="text-4xl my-10">
                    Myte is a storytelling tool that is made to turn your idea, or a universe you really like, into a tabletop roleplaying game for you and your friends to enjoy.
                </p>
                <p className="text-4xl">
                    Just give the storyteller wizard a prompt and start exploring the world and roll dice.
                </p>
            </div>
            <div className="w-1/2">
                <img src="DM.png" alt="Storyteller wizard" />
            </div>
        </section>
        <div className="flex items-center justify-center gap-4 p-8 pt-0">
            <ActionButton>
                <div className="font-bold text-l">Join now</div>
            </ActionButton>
        </div>
    </div>
    )
}