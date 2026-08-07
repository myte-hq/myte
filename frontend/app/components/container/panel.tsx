import { twMerge } from "tailwind-merge";

export default function Panel({
  title,
  className,
  children
}: {
  title?: string;
  className?: string;
  children?: React.ReactNode;
}) {
  return <section className={twMerge(
    "min-w-0 min-h-0 bg-panel p-4",
    className
  )}>
    {
      title
        ? <h3 className="font-medium text-l">{title}</h3>
        : null
    }
    {children}
  </section>
}
