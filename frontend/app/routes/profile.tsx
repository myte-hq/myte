import type { Route } from "./+types/profile";
import { useNavigate } from "react-router";
import { useEffect } from "react";
import { useParams } from "react-router";
import { supabase } from "~/library/supabase";

export function meta({ }: Route.MetaArgs) {
  return [
    { title: "Myte" },
    { name: "description", content: "Myte onboarding" },
  ];
}

export default function Profile() {
    const { id } = useParams();

    const navigate = useNavigate();

    useEffect(() => {
        const {
        data: { subscription },
        } = supabase.auth.onAuthStateChange((e) => {
        if (e === "SIGNED_OUT") {
            navigate("/auth");
        }
        });
        return () => subscription.unsubscribe();
    }, [navigate]);

    const handleLogout = async () => {
        await supabase.auth.signOut();
    };

    return (
        <section className="h-full flex">
            <section className="w-1/5 bg-white flex flex-col">
                <img src="/logo.png" alt="Myte smedjen logo" className="pt-8 pl-8 mr-8"/>
                <div className=" h-full flex flex-col items-center">
                    <div className="flex flex-1 flex-col justify-evenly items-start gap-8 pb-8">
                        <div className="flex flex-col text-background gap-4">
                            <a href="" className="text-4xl">Overview</a>
                            <a href="" className="text-4xl">Characters</a>
                            <a href="" className="text-4xl">Edit</a>
                        </div>
                        <div className="flex">
                            <button
                                    className="flex h-14 w-52 shrink-0 items-center justify-center rounded-4xl border-6 border-[#334C38]/80 bg-[#54745B] text-2xl leading-none inset-shadow-[2px_4px_4px_0_rgba(255,255,255,0.25)] cursor-pointer"
                                    onClick={handleLogout}
                                >
                                    Log out
                            </button>
                        </div>
                    </div>
                </div>
            </section>
            <section className="flex justify-center items-center h-full gap-4 w-4/5">
                <div className=" flex flex-col text-center">
                    <h1 className="text-4xl">Userprofile med id:</h1>
                    <p className="text-4xl">{id}</p>
                </div>
            </section>
        </section>
    )
}