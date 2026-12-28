//! Korean text of the network check details.
//!
//! The check script prints English only. Each entry pairs one English sentence with its Korean form.
//! `{}` matches a value in English, and `{0}` puts the first value into Korean. A sentence without
//! an entry stays in English, so a new message is never lost.

const OPTIONAL_SUFFIX: &str = " This channel is optional.";
const OPTIONAL_SUFFIX_KO: &str = " 이 채널은 선택 사항입니다.";

const DETAILS: &[(&str, &str)] = &[
    ("udr (hub={}, hub_subscription={}, next_hop={}; 0 public IPs)", "UDR (허브 {0}, 허브 구독 {1}, 다음 홉 {2}, 공용 IP 0개)"),
    ("nat (NAT gateway in the FDAI resource group; 1 egress public IP), hub={}", "NAT (FDAI 리소스 그룹의 NAT 게이트웨이, 아웃바운드 공용 IP 1개), 허브 {0}"),
    ("nat (NAT gateway in the FDAI resource group; 1 egress public IP)", "NAT (FDAI 리소스 그룹의 NAT 게이트웨이, 아웃바운드 공용 IP 1개)"),
    ("not configured (a new private deployment stops until --egress-mode udr or nat is set)", "설정되지 않았습니다. 새 비공개 배포는 --egress-mode udr 또는 nat을 지정해야 진행됩니다."),
    ("Hub VNet cannot be read: {}", "허브 VNet을 조회할 수 없습니다: {0}"),
    ("{} in subscription {} ({})", "{0} · 구독 {1} · 주소 대역 {2}"),
    ("{} overlaps {}, which the hub or one of its peers uses.", "{0} 대역이 허브 또는 허브의 피어가 사용하는 {1} 대역과 겹칩니다."),
    ("{} does not overlap the hub or its peers.", "{0} 대역은 허브 및 허브의 피어와 겹치지 않습니다."),
    ("{} is inside {}, which Azure Container Apps and AKS reserve. Choose another range such as 10.42.0.0/24. If the VNet already exists with this range, delete it or choose another VNet name.", "{0} 대역은 Azure Container Apps와 AKS가 예약한 {1}에 속합니다. 10.42.0.0/24처럼 다른 대역을 선택하세요. 이 대역으로 만든 VNet이 이미 있으면 삭제하거나 다른 VNet 이름을 사용하세요."),
    ("This account cannot run {} on the hub. A hub administrator must run the peering command that the deployment prints.", "이 계정에는 허브에 대한 {0} 권한이 없습니다. 배포가 출력하는 피어링 명령을 허브 관리자가 실행해야 합니다."),
    ("The hub is already connected to this VNet, so no peering permission is needed.", "허브가 이미 이 VNet과 연결되어 있어 피어링 권한이 필요하지 않습니다."),
    ("This account can create the hub side of the peering.", "이 계정으로 허브 쪽 피어링을 만들 수 있습니다."),
    ("The name {} belongs to a peering with another VNet. Choose another name.", "{0} 이름은 다른 VNet과의 피어링이 이미 사용하고 있습니다. 다른 이름을 입력하세요."),
    ("The peering {} already connects the two networks, so the installation uses it and not the name {}. To change the name, delete both sides of the peering, then test again.", "두 네트워크가 이미 피어링 {0}(으)로 연결되어 있어 {1} 이름 대신 기존 피어링을 그대로 사용합니다. 이름을 바꾸려면 양쪽 피어링을 모두 삭제한 뒤 다시 테스트하세요."),
    ("The peering {} does not allow network access or forwarded traffic, so outbound traffic through the hub can fail. Turn on both settings.", "피어링 {0}에서 가상 네트워크 액세스 또는 전달된 트래픽이 허용되지 않아 허브를 거치는 아웃바운드 통신이 실패할 수 있습니다. 두 설정을 모두 켜세요."),
    ("The peerings of the FDAI VNet cannot be read.", "FDAI VNet의 피어링을 조회할 수 없습니다."),
    ("The peering name {} can be used.", "피어링 이름 {0}을(를) 사용할 수 있습니다."),
    ("Permissions on the hub VNet cannot be read.", "허브 VNet의 권한을 조회할 수 없습니다."),
    ("The hub has a VPN or ExpressRoute gateway that the spoke can use.", "스포크가 사용할 수 있는 VPN 또는 ExpressRoute 게이트웨이가 허브에 있습니다."),
    ("The hub gateway is still being created or updated. Wait until it is Succeeded.", "허브 게이트웨이를 아직 만들거나 업데이트하고 있습니다. Succeeded 상태가 될 때까지 기다리세요."),
    ("The hub has a gateway, but its state cannot be read.", "허브에 게이트웨이가 있지만 상태를 조회할 수 없습니다."),
    ("The hub has no gateway. The Console is reachable only from networks that can already route to the spoke.", "허브에 게이트웨이가 없습니다. 이미 스포크로 라우팅되는 네트워크에서만 콘솔에 접속할 수 있습니다."),
    ("Load balancers in the hub subscription cannot be read.", "허브 구독의 부하 분산 장치를 조회할 수 없습니다."),
    ("{} is an Azure Firewall in the hub subscription.", "{0} 주소는 허브 구독의 Azure Firewall입니다."),
    ("No internal load balancer or Azure Firewall in the hub VNet uses {}.", "허브 VNet에서 {0} 주소를 사용하는 내부 부하 분산 장치나 Azure Firewall을 찾지 못했습니다."),
    ("Load balancer {} is not Standard SKU, so it cannot forward all ports.", "부하 분산 장치 {0}: Standard SKU가 아니어서 모든 포트를 전달할 수 없습니다."),
    ("Load balancer {} has no HA-ports rule for {}.", "부하 분산 장치 {0}: {1} 주소에 HA 포트 규칙이 없습니다."),
    ("Load balancer {} forwards all ports on {}.", "부하 분산 장치 {0}: {1} 주소에서 모든 포트를 전달합니다."),
    ("The backend of {} has no readable network interface.", "{0}: 백엔드의 네트워크 인터페이스를 조회할 수 없습니다."),
    ("IP forwarding is off on a firewall network interface behind {}.", "{0}: 뒤에 있는 방화벽 네트워크 인터페이스 중 IP 전달이 꺼진 것이 있습니다."),
    ("IP forwarding is on for every firewall network interface behind {}.", "{0}: 뒤에 있는 모든 방화벽 네트워크 인터페이스에서 IP 전달이 켜져 있습니다."),
    ("No recent health metric for {}. The firewall VMs may be stopped.", "{0}: 최근 상태 지표가 없습니다. 방화벽 VM이 꺼져 있을 수 있습니다."),
    ("Health probe of {}: {}% available.", "{0}: 상태 프로브 가용률 {1}%"),
    ("Every firewall behind {} fails its health probe.", "{0}: 뒤에 있는 모든 방화벽이 상태 프로브에 실패했습니다."),
    ("{}: DNS, TCP 443 and TLS work (HTTP {}, {}).", "{0}: DNS, TCP 443, TLS 정상 (HTTP {1}, {2})"),
    ("{}: DNS name does not resolve from the spoke.", "{0}: 스포크에서 DNS 이름을 확인할 수 없습니다."),
    ("{}: DNS lookup timed out from the spoke.", "{0}: 스포크에서 DNS 조회 시간이 초과되었습니다."),
    ("{}: TCP 443 is blocked or timed out from the spoke.", "{0}: 스포크에서 TCP 443이 차단되었거나 시간이 초과되었습니다."),
    ("{}: TLS failed. A firewall may be inspecting this traffic; exclude the host from TLS inspection.", "{0}: TLS 연결에 실패했습니다. 방화벽이 트래픽을 검사하고 있을 수 있으니 이 호스트를 TLS 검사에서 제외하세요."),
    ("{}: HTTPS failed (curl exit {}).", "{0}: HTTPS 연결에 실패했습니다 (curl 종료 코드 {1})."),
    ("The probe did not finish, so outbound access is not proven.", "프로브가 끝나지 않아 아웃바운드 접속을 확인하지 못했습니다."),
    ("The live probe needs a /24 or larger VNet; {} has no free range.", "실시간 프로브에는 /24 이상의 VNet이 필요합니다. {0} 대역에 남은 범위가 없습니다."),
    ("The probe cannot show that traffic used the NAT gateway. Check it after deployment.", "트래픽이 NAT 게이트웨이를 거쳤는지는 프로브로 확인할 수 없습니다. 배포 후 확인하세요."),
    ("The network check did not finish within {} seconds.", "네트워크 점검이 {0}초 안에 끝나지 않았습니다."),
    ("The network check could not start.", "네트워크 점검을 시작할 수 없습니다."),
    ("The network check stopped before it finished. Check that az and jq are installed and signed in.", "네트워크 점검이 끝나기 전에 중단되었습니다. az와 jq가 설치되어 있고 az에 로그인되어 있는지 확인하세요."),
    ("The network check is unavailable ({}).", "네트워크 점검을 사용할 수 없습니다 ({0})."),
    ("The VNet of this installation already exists with {}, not {}. Enter {}, or choose another VNet name.", "이 설치의 VNet이 이미 {0} 대역으로 있어 {1} 대역을 사용할 수 없습니다. {2}을(를) 입력하거나 다른 VNet 이름을 사용하세요."),
    ("The VNet of this installation already exists with {}.", "이 설치의 VNet이 이미 {0} 대역으로 있습니다."),
    ("{}: The TCP connection opens, but no TLS answer comes back.", "{0}: TCP 연결은 되지만 TLS 응답이 돌아오지 않습니다."),
    ("{}: TLS works, but no HTTPS answer comes back.", "{0}: TLS는 정상이지만 HTTPS 응답이 돌아오지 않습니다."),
    ("No range was entered, so the installation takes {}, the first range that is free now.", "대역을 입력하지 않아 지금 비어 있는 첫 대역 {0}을(를) 사용합니다."),
    ("No range was entered, and every range in the built-in list is in use. Enter a free /24 range.", "대역을 입력하지 않았고 기본 목록의 대역이 모두 사용 중입니다. 비어 있는 /24 대역을 입력하세요."),
    ("The VNets of the subscription cannot be read, so {} was not compared with them.", "구독의 VNet을 조회할 수 없어 {0} 대역이 겹치는지 확인하지 못했습니다."),
    ("{} overlaps {} of VNet {} in this subscription. The two networks can never be connected, so choose another range if they must be.", "{0} 대역이 이 구독의 VNet {2}에서 사용하는 {1} 대역과 겹칩니다. 두 네트워크를 서로 연결할 수 없으니, 연결해야 한다면 다른 대역을 선택하세요."),
    ("No other VNet in this subscription uses {}.", "이 구독의 다른 VNet은 {0} 대역을 사용하지 않습니다."),
    ("An Azure limit in {} is used up: {}. Delete unused resources, request a higher quota, or choose another region.", "{0} 리전의 Azure 할당량이 부족합니다: {1}. 사용하지 않는 리소스를 삭제하거나, 할당량 증가를 요청하거나, 다른 리전을 선택하세요."),
    ("The resource group {} already runs FDAI. This installation keeps its data and applies the values that you entered. To only change the version, use the update function of the Console.", "{0} 리소스 그룹에 FDAI가 이미 설치되어 있습니다. 이번 설치는 기존 데이터를 유지하고 입력한 값을 적용합니다. 버전만 바꾸려면 콘솔의 업데이트 기능을 사용하세요."),
    ("The Azure limits of {} cannot be read. The installation can stop if one is used up.", "{0} 리전의 Azure 할당량을 조회할 수 없습니다. 할당량이 부족하면 설치가 중단될 수 있습니다."),
    ("The network and Container Apps limits of {} have room for this installation.", "{0} 리전의 네트워크와 Container Apps 할당량이 이 설치에 충분합니다."),
    ("The file ~/.fdai/entra-client-secret does not exist on this computer. Unless this account can change the Entra app, the installation pauses at the sign-in stage.", "이 컴퓨터에 ~/.fdai/entra-client-secret 파일이 없습니다. 이 계정으로 Entra 앱을 변경할 수 없으면 로그인 설정 단계에서 설치가 한 번 멈춥니다."),
    ("The Entra tenant cannot be read, so the client secret was not checked.", "Entra 테넌트를 조회할 수 없어 클라이언트 시크릿을 확인하지 못했습니다."),
    ("The Entra tenant has no app with the App ID {}. Check the App ID. A new app can take a few minutes to appear.", "Entra 테넌트에 App ID가 {0}인 앱이 없습니다. App ID를 확인하세요. 새로 만든 앱은 표시되기까지 몇 분 걸릴 수 있습니다."),
    ("Entra accepted the client secret for the App ID {}.", "Entra가 App ID {0}의 클라이언트 시크릿을 확인했습니다."),
    ("Entra cannot be reached from this computer, so the client secret was not checked.", "이 컴퓨터에서 Entra에 연결할 수 없어 클라이언트 시크릿을 확인하지 못했습니다."),
    ("Entra refused the client secret in ~/.fdai/entra-client-secret for the App ID {}. It is wrong, expired, or saved with other text. Create a new secret and save only its value in the file.", "~/.fdai/entra-client-secret 파일의 클라이언트 시크릿을 Entra가 App ID {0}에 대해 거부했습니다. 값이 틀렸거나, 만료되었거나, 다른 글자가 함께 저장된 상태입니다. 새 시크릿을 만들어 그 값만 파일에 저장하세요."),
    ("Choose an outbound path: hub route (UDR) or NAT gateway.", "아웃바운드 경로를 선택하세요: 허브 경유(UDR) 또는 NAT 게이트웨이."),
    ("Select the hub VNet and the next hop for the hub route (UDR).", "허브 경유(UDR)에 사용할 허브 VNet과 다음 홉을 선택하세요."),
    ("Select a subscription to check the network.", "네트워크를 점검하려면 구독을 선택하세요."),
    ("The network check has not run for these values.", "이 입력값으로는 아직 네트워크 점검을 실행하지 않았습니다."),
    ("The tenant of the hub or spoke subscription cannot be read.", "허브 또는 스포크 구독의 테넌트를 조회할 수 없습니다."),
    ("Hub and spoke use the same Entra tenant.", "허브와 스포크가 같은 Entra 테넌트를 사용합니다."),
    ("Hub and spoke are in different Entra tenants. This deployment does not support that peering.", "허브와 스포크의 Entra 테넌트가 다릅니다. 이 배포는 테넌트 간 피어링을 지원하지 않습니다."),
    ("The existing network is kept and is not checked here.", "기존 네트워크를 그대로 사용하며 여기서는 점검하지 않습니다."),
];

/// Values that `{}` matched, or `None` when the text does not have this form.
fn capture<'a>(pattern: &str, text: &'a str) -> Option<Vec<&'a str>> {
    let mut parts = pattern.split("{}");
    let mut rest = text.strip_prefix(parts.next()?)?;
    let mut values = Vec::new();
    let mut parts = parts.peekable();
    while let Some(part) = parts.next() {
        let at = match (parts.peek(), part) {
            (None, "") => rest.len(),
            (None, _) => rest.strip_suffix(part)?.len(),
            _ => rest.find(part)?,
        };
        if at == 0 {
            return None;
        }
        values.push(&rest[..at]);
        rest = &rest[at + part.len()..];
    }
    rest.is_empty().then_some(values)
}

/// Korean form of a check detail. Unknown text comes back unchanged.
pub(crate) fn detail_ko(detail: &str) -> String {
    let (text, suffix) = match detail.strip_suffix(OPTIONAL_SUFFIX) {
        Some(text) => (text, OPTIONAL_SUFFIX_KO),
        None => (detail, ""),
    };
    for (en, ko) in DETAILS {
        let Some(values) = capture(en, text) else { continue };
        let mut out = (*ko).to_string();
        for (i, value) in values.iter().enumerate() {
            out = out.replace(&format!("{{{i}}}"), value);
        }
        return out + suffix;
    }
    detail.to_string()
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn details_are_translated_with_their_values() {
        assert_eq!(
            detail_ko("mcr.microsoft.com: DNS, TCP 443 and TLS work (HTTP 200, 10.0.0.4)."),
            "mcr.microsoft.com: DNS, TCP 443, TLS 정상 (HTTP 200, 10.0.0.4)"
        );
        assert_eq!(
            detail_ko("a.example: HTTPS failed (curl exit 56). This channel is optional."),
            "a.example: HTTPS 연결에 실패했습니다 (curl 종료 코드 56). 이 채널은 선택 사항입니다."
        );
        assert_eq!(detail_ko("vnet-hub in subscription sub-1 (10.0.0.0/16, 10.1.0.0/16)"), "vnet-hub · 구독 sub-1 · 주소 대역 10.0.0.0/16, 10.1.0.0/16");
        assert_eq!(detail_ko("A new message."), "A new message.");
    }

    /// A message added to the script without a Korean form fails here.
    #[test]
    fn every_message_of_the_check_script_has_a_korean_form() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../scripts/deployment/azure/");
        let script = ["lib/network-egress.sh", "lib/install-readiness.sh", "check-network-egress.sh"]
            .map(|file| std::fs::read_to_string(format!("{dir}{file}")).unwrap())
            .join("\n");
        let mut seen = 0;
        for line in script.lines().map(str::trim) {
            let quoted = if let Some((_, rest)) = line.split_once("fdai_net_check ") {
                let rest = rest.replacen("\"$bad\" ", "", 1);
                let Some((_, rest)) = rest.split_once('"') else { continue };
                rest.to_string()
            } else if let Some((_, rest)) = line.split_once(" detail=\"") {
                rest.to_string()
            } else {
                continue;
            };
            let Some((text, _)) = quoted.split_once('"') else { continue };
            // These carry a command result or a second variable; the cases above cover their form.
            if text.contains("$(") || text.starts_with("channel:") || matches!(text, "$detail" | "$id") {
                continue;
            }
            let mut sample = String::new();
            let mut rest = text;
            while let Some((before, after)) = rest.split_once("${") {
                sample.push_str(before);
                sample.push('7');
                rest = after.split_once('}').unwrap().1;
            }
            sample.push_str(rest);
            assert_ne!(detail_ko(&sample), sample, "no Korean form for: {text}");
            seen += 1;
        }
        assert!(seen >= 20, "only {seen} messages found");
    }
}
