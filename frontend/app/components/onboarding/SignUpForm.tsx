import { Form, useNavigate } from "react-router";
import { useState, type FormEvent } from "react";
import { supabase } from "../../library/supabase.js";
import InputField from "../InputField";

export default function SignUpform () {
    const [error, setError] = useState<string | null>(null);
    const [isSubmitting, setIsSubmitting] = useState(false);
    const navigate = useNavigate();

    const handleSubmit = async (event: FormEvent<HTMLFormElement>) => {
        event.preventDefault();
        setError(null);
        setIsSubmitting(true);
    
        const formData = new FormData(event.currentTarget);

        const email = formData.get("email")?.toString().trim().toLowerCase();
        const password = formData.get("password")?.toString();
        const confirmPassword = formData.get("confirmPassword")?.toString();


        if (!email || !password || !confirmPassword) {
        setError("All fields are required");
        setIsSubmitting(false);
        return;
        }

        if (password !== confirmPassword) {
        setError("Passwords do not match");
        setIsSubmitting(false);
        return;
        }

        if (password.length < 6) {
        setError("Password must be at least 6 characters");
        setIsSubmitting(false);
        return;
        }

        try {
        // create supabase auth user only
        const { data, error: authError } = await supabase.auth.signUp({
            email,
            password,
        });
        if (authError) {
            console.log(authError);
            if (authError.message.includes("rate limit")) {
                setError("Too many sign-up attempts. Please wait a moment and try again.");
            } else {
                setError(authError.message);
            }
            setIsSubmitting(false);
            return; 
        } 
        if (data?.user?.id) {
            // laver en tom row med det samme når vi opretter en bruger
            const response = await fetch("http://localhost:3000/users", {
                method: "POST",
                headers: { "Content-Type": "application/json" },
                body: JSON.stringify({ id: data.user.id })
            });

            if (!response.ok) {
                setError("Failed to create user profile");
                return;
            }
        }
        
        } catch (error) {
        console.error("Signup error:", error);
        setError("An unexpected error occured on signup");
        setIsSubmitting(false);

        
        }

        console.log({ email, password });

        setIsSubmitting(false);

        navigate("/onboarding", { replace: true });
    }

    return (
        <section className="bg-white w-1/2">
            <div className="flex min-h-screen flex-col items-center justify-center">
                <div className="flex flex-none items-center justify-center pb-8 pt-20">
                    <h1 className="text-background text-7xl text-center">
                        Create Account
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
                            autoComplete="new-password"
                            required
                            placeholder="Password"
                            minLength={6}
                        />
                    </div>
                    {/* confirm password input*/}
                    <div className="w-full">
                        <InputField
                            type="password"
                            id="confirmPassword"
                            name="confirmPassword"
                            required
                            placeholder="Confirm Password"
                            minLength={6}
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
                            "Sign up"
                        )}
                        </button>
                    </div>
                {error && <p className="text-red-600">{error}</p>}
                </Form>
            </div>
        </section>
    )
}