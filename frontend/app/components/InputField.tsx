import type { InputHTMLAttributes } from "react";

type InputFieldProps = InputHTMLAttributes<HTMLInputElement> & {
    label?: string;
    showLabel?: boolean;
};

export default function InputField({
    type = "text",
    id,
    name,
    label,
    showLabel = false,
    ...rest
}: InputFieldProps) {

    return (
        <>
            {label && (
                <label
                    htmlFor={id}
                    className={showLabel ? "" : "sr-only"}
                >
                    {label}
                </label>
            )}    
            <input
                type={type}
                id={id}
                name={name}
                {...rest}
                className="text-[#334C38] w-full h-10 border-3 rounded-4xl border-[#334C38]/80 inset-shadow-[2px_4px_4px_0_rgba(255,255,255,0.25)] leading-nonep placeholder-[#54745B] p-4 bg-white"
            />    
      </>
    )
}