import { Form, useNavigate } from "react-router";
import { useState, type FormEvent } from "react";
import { supabase } from "../../library/supabase.js";
import InputField from "../InputField";

export default function SignInform () {
    const navigate = useNavigate();
    const [error, setError] = useState<string | null>(null);
    const [isSubmitting, setIsSubmitting] = useState(false);

    const handleSubmit = async (event: FormEvent<HTMLFormElement>) => {
        event.preventDefault();
        setIsSubmitting(true);
        setError(null);
        
        const formData = new FormData(event.currentTarget);

        const email = formData.get("email")?.toString().trim().toLowerCase();
        const password = formData.get("password")?.toString();

        if (!email || !password) {
        setError("All fields are required");
        setIsSubmitting(false);
        return;
        }
    
        const { data, error: authError } = await supabase.auth.signInWithPassword({
            email,
            password,
        });

        if (authError) {
            setError(authError.message);
            setIsSubmitting(false);
            return;
        }

        console.log({ email, password });

        const userId = data.user?.id;

        if (userId) {
            navigate(`/users/${userId}`, { replace: true });
        }
    }

    return (
        <section className="bg-white w-1/2">
            <img src="/logo.png" alt="Myte smedjen logo" className="pt-8 pl-8"/>
            <div className="flex flex-col items-center gap-10">
                <div className="flex flex-none items-center justify-center pb-8 pt-20">
                    <h1 className="text-background text-7xl text-center">
                        Sign in to Myte
                    </h1>
                </div>
                <Form method="post" onSubmit={handleSubmit} className="flex min-h-72 w-3/5 flex-col justify-evenly">
                    {/* Email input */}
                    <div className="w-full">
                        <InputField
                            type="email"
                            id="email"
                            name="email"
                            autoComplete="email"
                            required
                            placeholder="E-mail"
                            autoFocus
                        />
                    </div>
                    {/* password input */}
                    <div className="w-full">
                        <InputField
                            type="password"
                            id="password"
                            name="password"
                            required
                            placeholder="Password"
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
                            "Sign in"
                        )}
                        </button>
                    </div>
                {error && <p className="text-red-600">{error}</p>}
                </Form>
            </div>
        </section>
    )
}