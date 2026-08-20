import type { Route } from "./+types/landingPage";
import { Link } from "react-router";

export function meta({ }: Route.MetaArgs) {
  return [
    { title: "Myte" },
    { name: "description", content: "Myte landing page" },
  ];
}

export default function App(){
    const sessionId = "d107a096-3697-49d1-9387-a107937990fa";
    return (
    <div className="h-screen overflow-hidden font-serif">
        <div className="absolute inset-0 bg-[radial-gradient(ellipse_at_center,#021D08_0%,transparent_85%)] blur-4xl" />
            <div className="mx-20 pt-10 relative z-10 ">
                <section className="flex h-50 justify-between">
                    <img src="logo.png" alt="Myte Smedjen logo" className="h-24"/>
                    <h1 className="text-7xl self-end mb-4 text-shadow-[5px_0_4px_#07250D]">Join Myte today and begin your adventure!</h1>
                    <div className=" border-6 border-[#D2EBD2] rounded-full px-10 overflow-hidden"><img src="wizard.svg" alt="" /></div>
                </section>
                <section className="my-8">
                    <p className="text-4xl text-center">
                        Myte is a storytelling tool that is made to turn your idea, or a universe you really like, into a tabletop roleplaying game for you and your friends to enjoy.
                    </p>
                <section className="flex mx-16 mt-4">
                    <div className="flex">
                        <div className="relative w-3/5 overflow-hidden rounded-3xl">
                            <div className="p-12 mx-17">
                                <p className="text-4xl">
                                    Say hello to the storyteller wizard! Your friend that will help finish your ideas and write them into a complete world with locations and lore.
                                </p>
                                <div className="my-12 flex gap-4 ml-10">
                                    <img src="line.svg" alt="" />
                                    <img src="star.svg" alt="" />
                                    <img src="line.svg" alt="" />
                                </div>
                                <p className="text-4xl">
                                    Just give the storyteller wizard a prompt and start exploring the world and roll dice.
                                </p>
                            </div>
                                </div>
                            <div className="flex flex-1 items-center justify-center">
                            <Link to={`/sessions/${sessionId}`} className="flex flex-col items-center justify-center w-100 h-30 bg-[#54745B] border-6 rounded-4xl border-[#334C38]/80 inset-shadow-[2px_4px_4px_0_rgba(255,255,255,0.25)] cursor-pointer leading-none">
                                <div className="text-5xl">Join now!</div>
                            </Link>
                        </div>
                    </div>
                </section>
            </section>
        </div>
        <img src="wizard-walk.gif" alt="" className=" -mt-30 w-full"/>
    </div>
    )
}