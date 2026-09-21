import type { Route } from "./+types/auth-page";
import SignUpform from "~/components/onboarding/SignUpForm";
import SignInform from "~/components/onboarding/SignInForm";
import { useState } from "react";

export function meta({ }: Route.MetaArgs) {
  return [
    { title: "Myte" },
    { name: "description", content: "Myte onboarding" },
  ];
}

export default function AuthPage() {
    const [isSignIn, setIsSignIn] = useState(false);

    function handleClick() {
        setIsSignIn((current) => {
        return !current;
        });
    }

    if(isSignIn === false) {
        return (
            <section className="flex min-h-screen font-serif overflow-hidden">
                <section className="w-1/2">
                    <img src="/logo.png" alt="Myte smedjen logo" className="pt-8 pl-8"/>
                    <div className=" flex items-center">
                        <div className="flex ml-10 mt-20">
                            <img src="wizard-full.svg" alt="" className="opacity-60 w-56" />
                            <div className="flex flex-col items-center justify-center gap-14">
                                <h1 className="text-7xl">Welcome back!</h1>
                                <p className="text-center text-4xl w-100">Sign in to keep exploring your worlds</p>
                                <button
                                    type="button"
                                    className="flex h-14 w-52 shrink-0 flex-col items-center justify-center rounded-4xl border-6 border-[#334C38]/80 bg-[#54745B] text-2xl leading-none inset-shadow-[2px_4px_4px_0_rgba(255,255,255,0.25)] cursor-pointer"
                                    onClick={handleClick}
                                >
                                    Sign in
                                </button>
                            </div>
                        </div>
                    </div>
                </section>
                <SignUpform />
            </section>
        )
    }

    return (
        <section className="flex min-h-screen font-serif overflow-hidden">
            <SignInform />
            <section className="w-1/2">
                <img src="wizard-full.svg" alt="" className="flex justify-self-end rotate-220 w-80 opacity-80 -mt-50 -mr-5" />
                <div className="flex flex-col items-center justify-center gap-8 -mt-10">
                    <h1 className="text-7xl">New user?</h1>
                    <p className="w-110 text-center text-4xl">
                        Create a user to keep track of all your stories
                    </p>
                    <button
                    type="button"
                    className="flex h-14 w-52 shrink-0 items-center justify-center rounded-4xl border-6 border-[#334C38]/80 bg-[#54745B] text-2xl leading-none inset-shadow-[2px_4px_4px_0_rgba(255,255,255,0.25)] cursor-pointer"
                    onClick={handleClick}
                    >
                        Sign up
                    </button>
                </div>
            </section>
        </section>
    )


}