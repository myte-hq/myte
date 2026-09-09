import { match, P } from "ts-pattern";

/**
 * Render an `unknown` javascript object as key-value pairs.
 * Built to support the args given to worker tools, which sometimes contains newline symbols.
 */
export default function JsonContent({ source }: { source: unknown }) {
  return match(source)
    .with(P.record(P.string, P.unknown), (record) =>
      <dl>
        {
          Object.entries(record).map(([key, value]) => (
            <div key={key}>
              <dt className="font-semibold capitalize">{key}:</dt>
              <dd className="pl-4">{renderValue(value, key)}</dd>
            </div>
          ))
        }
      </dl>
    )
    .otherwise(() => <pre>{JSON.stringify(source, null, 2)}</pre>);
  ;
}

function renderValue(value: unknown, reactKey: string): React.ReactNode {
  return match(value)
    .with(P.string, (s) => <span className="whitespace-pre-wrap">{s}</span>)
    .with(P.number, P.boolean, (v) => <span>{String(v)}</span>)
    .with(P.nullish, () => <em>null</em>)
    .with(P.record(P.string, P.unknown), (record) => (
      <JsonContent key={reactKey} source={record} />
    ))
    .otherwise(() => <pre>{JSON.stringify(value)}</pre>);
}
