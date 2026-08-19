import { twMerge } from "tailwind-merge";

export default function Panel({
  title,
  action,
  className,
  children,
}: {
  title?: string;
  action?: React.ReactNode;
  className?: string;
  children?: React.ReactNode;
}) {
  return (
    <section className={twMerge("min-w-0 min-h-0 bg-panel p-4", className)}>
      {title ? (
        <div className="flex items-center justify-between">
          <h3 className="font-medium text-l">{title}</h3>
          {action}
        </div>
      ) : null}
      {children}
    </section>
  );
}
