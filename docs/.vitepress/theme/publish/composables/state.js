export function forget(...records) {
  for (const record of records) for (const key of Object.keys(record)) delete record[key];
}

export const any = (record) => Object.values(record).some(Boolean);
