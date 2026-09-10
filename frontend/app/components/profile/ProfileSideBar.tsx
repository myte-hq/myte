import { useEffect } from "react";
import { useNavigate, NavLink } from "react-router";
import { supabase } from "~/library/supabase";

type ProfileSideBarProps = {
  activeSection?: "overview" |"sessions" | "characters" | "edit profile";
  userId?: string;
};

export default function ProfileSideBar ({
    activeSection = "overview",
    userId,
}: ProfileSideBarProps) {
    const base = userId ? `/users/${userId}` : "/users";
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
            <section className="w-1/5 bg-white flex flex-col">
                <img src="/logo.png" alt="Myte smedjen logo" className="pt-8 pl-8 mr-8"/>
                <div className=" h-full flex flex-col items-center">
                    <div className="flex flex-1 flex-col justify-evenly items-start gap-8 pb-8">
                        <div className="flex flex-col text-background gap-4">
                            {activeSection === "overview" ? (
                                <span className="text-4xl underline underline-offset-8">Overview</span>
                            ) : (
                                <NavLink to={base} className="text-4xl">
                                Overview
                                </NavLink>
                            )}

                            {activeSection === "sessions" ? (
                                <span className="text-4xl underline underline-offset-8">Sessions</span>
                            ) : (
                                <NavLink to={`${base}/sessions`} className="text-4xl">
                                Sessions
                                </NavLink>
                            )}

                            {activeSection === "characters" ? (
                                <span className="text-4xl underline underline-offset-8">Characters</span>
                            ) : (
                                <NavLink to={`${base}/characters`} className="text-4xl">
                                Characters
                                </NavLink>
                            )}

                            {activeSection === "edit profile" ? (
                                <span className="text-4xl underline underline-offset-8">Edit Profile</span>
                            ) : (
                                <NavLink to={`${base}/edit`} className="text-4xl">
                                Edit Profile
                                </NavLink>
                            )}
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
    )
}