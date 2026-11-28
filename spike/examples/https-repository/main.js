function refresh({ source }) {
  if (source.status === "unconfigured") return { card: "請授權 HTTPS 資料來源" };
  if (source.status === "offline") return { card: "倉庫資料暫不可用" };
  const repository = JSON.parse(source.text);
  return { card: "Rust · " + repository.stargazers_count + " 星標" };
}
