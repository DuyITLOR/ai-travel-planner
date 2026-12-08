/** URL công khai của một file trong bucket public của Supabase Storage. */
export function publicUrl(supabaseUrl: string, bucket: string, path: string): string {
  const encoded = path.split('/').map(encodeURIComponent).join('/');
  return `${supabaseUrl}/storage/v1/object/public/${bucket}/${encoded}`;
}
