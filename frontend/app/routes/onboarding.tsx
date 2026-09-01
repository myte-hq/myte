import type { Route } from "./+types/onboarding";
import { Form, useNavigate } from "react-router";
import InputField from "../components/InputField";
import { useState, type FormEvent } from "react";
import { supabase } from "~/library/supabase";
import ProtectedRoute from "~/components/ProtectedRoute";

export function meta({ }: Route.MetaArgs) {
  return [
    { title: "Myte" },
    { name: "description", content: "Myte onboarding" },
  ];
}

export default function Onboarding () {

    const [error, setError] = useState<string | null>(null);
    const [isSubmitting, setIsSubmitting] = useState(false);
    const navigate = useNavigate();

    const handleSubmit = async (event: FormEvent<HTMLFormElement>) => {
        event.preventDefault();
        setError(null);
        setIsSubmitting(true);

        const formData = new FormData(event.currentTarget);

        const first_name = formData.get("first_name")?.toString().trim();
        const last_name = formData.get("last_name")?.toString().trim();
        const username = formData.get("username")?.toString().trim();

        if (!first_name || !last_name || !username) {
        setError("All fields are required");
        setIsSubmitting(false);
        return;
        }

        try {
            const base = import.meta.env.VITE_API_BASE || "";
            
            const { data } = await supabase.auth.getUser();
            const id = data.user?.id;

            if (!id) {
                setError("User not found");
                return;
            }

            const response = await fetch(`${base}/users/${id}`, {
                method: "PATCH",
                headers: { "Content-Type": "application/json" },
                body: JSON.stringify({ 
                    first_name: first_name, 
                    last_name: last_name,
                    username: username
                }),
            });

            if (!response.ok) {
                throw new Error(`Failed to create session: ${response.status}`);
            }

            const body = await response.json();
            const user = body.result?.[0];

            if (user?.id) {
                setIsSubmitting(false);
                navigate(`/users/${user.id}`);
            }
        } catch (error) {
            console.error("Could not update user:", error);
        }
    }

    return (
        <ProtectedRoute>
            <section className="flex min-h-screen font-serif overflow-hidden">
                <section className="w-1/2">
                    <img src="/logo.png" alt="Myte smedjen logo" className="pt-8 pl-8"/>
                    <div className="relative flex justify-center h-full">
                        <div className="flex">
                            <div className="flex flex-col items-center gap-14 ml-10 mt-38">
                                <h1 className="text-7xl">Welcome to Myte</h1>
                                <p className="text-center text-4xl w-100">You're almost ready to create your first campaign!</p>
                                <p className="text-center text-4xl w-100">We just need some information</p>
                            </div>
                        </div>
                        <img src="wizard-full.svg" alt="" className="absolute opacity-60 w-130 -left-35 -bottom-40" />
                    </div>
                </section>
                <section className="bg-white w-1/2">
                    <div className="flex min-h-screen flex-col items-center justify-center">
                        <div className="flex flex-none items-center justify-center pb-8 pt-20">
                            <h1 className="text-background text-7xl text-center">
                                User info
                            </h1>
                        </div>                
                        <Form method="post" onSubmit={handleSubmit} className="flex min-h-72 w-3/5 flex-col justify-evenly">
                            {/* Firstname input */}
                            <div className="w-full">
                                <InputField
                                    type="first_name"
                                    id="first_name"
                                    name="first_name"
                                    autoComplete="first_name"
                                    required
                                    placeholder="First name"
                                    autoFocus
                                />
                            </div>
                            {/* Lastname input */}
                            <div className="w-full">
                                <InputField
                                    type="last_name"
                                    id="last_name"
                                    name="last_name"
                                    autoComplete="last_name"
                                    required
                                    placeholder="Last name"
                                />
                            </div>
                            {/* Username input*/}
                            <div className="w-full">
                                <InputField
                                    type="username"
                                    id="username"
                                    name="username"
                                    required
                                    placeholder="Username"
                                />
                            </div>
                            <div className="flex justify-center">
                                <button
                                    className="flex h-14 w-52 shrink-0 items-center justify-center rounded-4xl border-6 border-[#334C38]/80 bg-[#54745B] text-2xl leading-none inset-shadow-[2px_4px_4px_0_rgba(255,255,255,0.25)] cursor-pointer"
                                    type="submit"
                                    disabled={isSubmitting}
                                >
                                {isSubmitting ? (
                                    <>
                                    ...
                                    </>
                                ) : (
                                    "Save info"
                                )}
                                </button>
                            </div>
                        {error && <p className="text-red-600">{error}</p>}
                        </Form>
                    </div>
                </section>
            </section>
        </ProtectedRoute>
    )
}