/** A stand-in for `next/image`: a plain image. */
export default function Image({ src, alt, width, height, priority: _priority, fill: _fill, unoptimized: _unoptimized, ...rest }: React.ImgHTMLAttributes<HTMLImageElement> & { src: string; priority?: boolean; fill?: boolean; unoptimized?: boolean }) {
  return <img src={src} alt={alt ?? ""} width={width} height={height} {...rest} />;
}
