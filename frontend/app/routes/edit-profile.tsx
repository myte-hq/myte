import type { Route } from "./+types/edit-profile";
import { useParams, Form, useNavigate, NavLink } from "react-router";
import { useState, type FormEvent } from "react";
import ProtectedRoute from "~/components/ProtectedRoute"
import ProfileSideBar from "~/components/profile/ProfileSideBar";
import InputField from "~/components/InputField";

export function meta({ }: Route.MetaArgs) {
  return [
    { title: "Myte" },
    { name: "description", content: "Myte profile" },
  ];
}

export default function EditProfile () {
    const { id } = useParams();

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

        const payload: Record<string, string> = {};

        if (first_name !== undefined && first_name !== "") {
        payload.first_name = first_name;
        }

        if (last_name !== undefined && last_name !== "") {
        payload.last_name = last_name;
        }

        if (username !== undefined && username !== "") {
        payload.username = username;
        }

        if (Object.keys(payload).length === 0) {
            setError("Can't save with empty fields");
            return;
        }

        try {
            const base = import.meta.env.VITE_API_BASE || "";

            const response = await fetch(`${base}/users/${id}`, {
                method: "PATCH",
                headers: { "Content-Type": "application/json" },
                body: JSON.stringify(payload),
            });

            if (!response.ok) {
                throw new Error(`Failed to update info: ${response.status}`);
            }

            const body = await response.json();
            const user = body.result?.[0];

            if (user?.id) {
                setIsSubmitting(false);
                navigate(`/users/${user.id}`);
            }
        } catch (error) {
            console.error("Could not update info:", error);
        }
    }

    return (
        <ProtectedRoute>
                <section className="h-full flex">
                    <ProfileSideBar activeSection="edit profile" userId={id}/>
                    <section className="flex flex-col justify-center items-center h-full gap-4 w-4/5">
                        <div className="flex flex-none items-center justify-center pb-8 pt-20">
                            <h1 className="text-7xl text-center">
                                Edit info
                            </h1>
                        </div>  
                            <Form method="post" onSubmit={handleSubmit} className="flex min-h-72 w-3/5 flex-col justify-evenly">
                                <div className="flex w-full gap-4">
                                    <div className=" border-6 border-[#D2EBD2] rounded-full px-10 overflow-hidden h-full">
                                        <img src="/wizard-full.svg" alt=""/>
                                    </div>
                                <div className="flex flex-col w-3/5 justify-evenly">
                                    {/* Firstname input */}
                                    <div className="w-full">
                                        <InputField
                                            type="first_name"
                                            id="first_name"
                                            name="first_name"
                                            autoComplete="first_name"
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
                                            placeholder="Last name"
                                        />
                                    </div>
                                    {/* Username input*/}
                                    <div className="w-full">
                                        <InputField
                                            type="username"
                                            id="username"
                                            name="username"
                                            placeholder="Username"
                                        />
                                    </div>
                                </div>
                                    </div>
                                <div className="flex justify-center gap-4">
                                    <NavLink
                                        to={`/users/${id}`}
                                        className="flex h-14 w-52 shrink-0 items-center justify-center rounded-4xl border-6 border-[#334C38]/80 bg-[#868B87] text-2xl leading-none inset-shadow-[2px_4px_4px_0_rgba(255,255,255,0.25)] cursor-pointer"
                                    >
                                        Cancel
                                    </NavLink>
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
                    </section>
            </section>
        </ProtectedRoute>
    )
}