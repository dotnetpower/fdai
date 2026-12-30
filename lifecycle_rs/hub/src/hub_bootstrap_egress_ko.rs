// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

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
    ("{}: TLS failed. The firewall closed the connection, because it blocks this name or inspects the traffic. Allow the host, without TLS inspection.", "{0}: TLS 연결에 실패했습니다. 방화벽이 이 이름을 막거나 트래픽을 검사하면서 연결을 끊었습니다. 이 호스트를 TLS 검사 없이 허용하세요."),
    ("{}: HTTPS failed (curl exit {}).", "{0}: HTTPS 연결에 실패했습니다 (curl 종료 코드 {1})."),
    ("The probe did not finish, so outbound access is not proven.", "프로브가 끝나지 않아 아웃바운드 접속을 확인하지 못했습니다."),
    ("The live probe needs a /24 or larger VNet; {} has no free range.", "실시간 프로브에는 /24 이상의 VNet이 필요합니다. {0} 대역에 남은 범위가 없습니다."),
    ("This computer gets no answer from the FDAI network ({}, TCP 443). The Console will not open from here until the firewall and the routes allow TCP 443 from the user computers to the range of the FDAI VNet.", "이 컴퓨터에서 FDAI 네트워크({0}, TCP 443)에 닿지 않습니다. 사용자 PC 대역에서 FDAI VNet 대역으로 가는 TCP 443을 방화벽과 경로에서 열어야 이 컴퓨터에서 콘솔이 열립니다."),
    ("This computer reaches the FDAI network ({}, TCP 443), so the Console can open from here after the installation.", "이 컴퓨터에서 FDAI 네트워크({0}, TCP 443)에 닿습니다. 설치가 끝나면 여기에서 콘솔을 열 수 있습니다."),
    ("The way from this computer to the FDAI network could not be tested (curl exit {}).", "이 컴퓨터에서 FDAI 네트워크로 가는 길을 시험하지 못했습니다 (curl 종료 코드 {0})."),
    ("The probe cannot show that traffic used the NAT gateway. Check it after deployment.", "트래픽이 NAT 게이트웨이를 거쳤는지는 프로브로 확인할 수 없습니다. 배포 후 확인하세요."),
    ("The network check did not finish within {} seconds.", "네트워크 점검이 {0}초 안에 끝나지 않았습니다."),
    ("The network check could not start.", "네트워크 점검을 시작할 수 없습니다."),
    ("The network check stopped before it finished. Check that az and jq are installed and signed in.", "네트워크 점검이 끝나기 전에 중단되었습니다. az와 jq가 설치되어 있고 az에 로그인되어 있는지 확인하세요."),
    ("The network check is unavailable ({}).", "네트워크 점검을 사용할 수 없습니다 ({0})."),
    ("The VNet of this installation already exists with {}, not {}. Enter {}, or choose another VNet name.", "이 설치의 VNet이 이미 {0} 대역으로 있어 {1} 대역을 사용할 수 없습니다. {2}을(를) 입력하거나 다른 VNet 이름을 사용하세요."),
    ("The VNet of this installation already exists with {}.", "이 설치의 VNet이 이미 {0} 대역으로 있습니다."),
    ("{}: The TCP connection opens, but no TLS answer comes back.", "{0}: TCP 연결은 되지만 TLS 응답이 돌아오지 않습니다."),
    ("{}: TLS works, but no HTTPS answer comes back.", "{0}: TLS는 정상이지만 HTTPS 응답이 돌아오지 않습니다."),
    ("No range was entered, so the installation assigns a free /24 automatically: now {}. Azure does not know your on-premises ranges. Enter a range yourself if this one is in use there.", "대역을 입력하지 않아 설치할 때 비어 있는 IP 대역을 자동으로 할당합니다(현재 {0}). 사내망에서 쓰는 대역은 Azure에서 알 수 없으니, 사내망과 겹치면 직접 입력하세요."),
    ("No range was entered, and no free /24 was found for the automatic assignment. Enter a free /24 range.", "대역을 입력하지 않았고 자동으로 할당할 빈 /24 대역도 찾지 못했습니다. 비어 있는 /24 대역을 입력하세요."),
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
    ("Azure Policy refuses planned resources: {}. Ask the policy owner for an exemption, or change the setting that the policy names.", "Azure Policy가 만들 리소스를 거부합니다: {0}. 정책 담당자에게 예외를 요청하거나, 정책이 가리키는 설정을 바꾸세요."),
    ("Azure Policy cannot be asked with this account, so a policy can still stop the installation.", "이 계정으로는 Azure Policy에 물어볼 수 없어, 정책 때문에 설치가 멈출 수 있습니다."),
    ("Azure Policy refuses resources that the installation can do without or replace: {}.", "Azure Policy가 일부 리소스를 거부하지만, 없어도 되거나 다른 방식으로 대신할 수 있어 설치는 계속됩니다: {0}."),
    ("Azure Policy accepts the planned resources, but gave no answer for {} of {}.", "Azure Policy가 만들 리소스를 허용하지만, {1}개 중 {0}개는 답을 받지 못했습니다."),
    ("Azure Policy accepts all {} planned resources.", "만들 리소스 {0}개를 Azure Policy가 모두 허용합니다."),
    ("Azure validated the deployment of all {} planned resources: names, region, sizes and quota.", "만들 리소스 {0}개의 이름, 리전, 크기, 할당량을 Azure가 검증했습니다."),
    ("Azure would refuse this deployment: {}", "이대로 배포하면 Azure가 거부합니다: {0}"),
    ("This account cannot create all planned resources. The installation stops there and shows the command for an administrator. {}", "이 계정의 권한으로는 일부 리소스를 만들 수 없습니다. 설치가 그 단계에서 멈추고 관리자가 실행할 명령을 보여 줍니다. {0}"),
    ("Azure cannot validate the deployment yet, because the subscription has to register resource providers first. The installation does that.", "구독에 리소스 공급자가 아직 등록되지 않아 Azure가 배포를 검증하지 못했습니다. 등록은 설치가 알아서 합니다."),
    ("Azure did not validate the deployment, so an unknown Azure limit can still stop the installation.", "Azure의 배포 검증 결과를 받지 못해, 미리 알 수 없는 Azure 제한으로 설치가 멈출 수 있습니다."),
    ("Azure did not say whether {} can create an Azure Database for PostgreSQL.", "{0} 리전에 Azure Database for PostgreSQL을 만들 수 있는지 확인하지 못했습니다."),
    ("Azure does not let this subscription create an Azure Database for PostgreSQL in {}. Choose another region or a setup without this service, or ask Azure support to open the region.", "이 구독은 {0} 리전에 Azure Database for PostgreSQL을 만들 수 없습니다. 다른 리전이나 이 서비스를 쓰지 않는 구성을 선택하거나, Azure 지원에 리전 사용을 요청하세요."),
    ("{} offers no zone-redundant PostgreSQL server for this subscription, and the production mode needs one. Choose another region or a setup without this service.", "{0} 리전에서는 이 구독으로 영역 중복 PostgreSQL 서버를 만들 수 없는데, 운영 모드에는 이 서버가 필요합니다. 다른 리전이나 이 서비스를 쓰지 않는 구성을 선택하세요."),
    ("{} offers none of the PostgreSQL sizes that the installation uses. Choose another region or a setup without this service.", "{0} 리전에는 설치에 쓰는 PostgreSQL 크기가 없습니다. 다른 리전이나 이 서비스를 쓰지 않는 구성을 선택하세요."),
    ("{} can create the planned Azure Database for PostgreSQL.", "{0} 리전에 Azure Database for PostgreSQL을 만들 수 있습니다."),
    ("The Lifecycle Hub would use resources of FDAI: {}. Enter other names, or install the Lifecycle Hub in its own resource group.", "Lifecycle Hub가 FDAI의 리소스를 쓰게 됩니다: {0}. 다른 이름을 입력하거나 Lifecycle Hub 전용 리소스 그룹에 설치하세요."),
    ("The resource group {} holds FDAI. Choose another one for the Lifecycle Hub, or a removal of FDAI also removes the Lifecycle Hub.", "{0} 리소스 그룹에 FDAI가 설치되어 있습니다. 같이 두면 FDAI를 지울 때 Lifecycle Hub도 지워지므로 다른 리소스 그룹을 선택하세요."),
    ("The Lifecycle Hub uses no resource of FDAI.", "Lifecycle Hub가 FDAI 리소스와 겹치지 않습니다."),
    ("The locks of the target cannot be read.", "대상의 리소스 잠금을 조회할 수 없습니다."),
    ("A read-only lock stops every change of the target: {}. Remove the lock for the time of the installation.", "읽기 전용 잠금이 걸려 있어 대상을 바꿀 수 없습니다: {0}. 설치하는 동안 잠금을 해제하세요."),
    ("No read-only lock stops the installation.", "설치를 막는 읽기 전용 잠금이 없습니다."),
    ("The resource group {} of the existing private DNS zones cannot be read with this account.", "기존 프라이빗 DNS 영역이 있는 {0} 리소스 그룹을 이 계정으로 조회할 수 없습니다."),
    ("The resource group {} lacks these private DNS zones: {}. Create them, or let the installation create its own zones.", "{0} 리소스 그룹에 필요한 프라이빗 DNS 영역이 없습니다: {1}. 영역을 만들거나, 설치가 새로 만들도록 설정하세요."),
    ("All existing private DNS zones that the installation needs are in {}.", "설치에 필요한 기존 프라이빗 DNS 영역이 {0}에 모두 있습니다."),
    ("The Azure CLI has the containerapp extension.", "Azure CLI에 containerapp 확장이 있습니다."),
    ("The Azure CLI extension containerapp is missing. The installation downloads it.", "Azure CLI에 containerapp 확장이 없습니다. 설치할 때 내려받습니다."),
    ("The Azure CLI extension containerapp is missing, and this computer cannot download it. Run this on a computer with access, or allow aka.ms and azcliprod.blob.core.windows.net: az extension add --name containerapp", "Azure CLI에 containerapp 확장이 없고, 이 컴퓨터에서 내려받을 수도 없습니다. 방화벽에서 aka.ms와 azcliprod.blob.core.windows.net을 허용한 뒤 실행하세요: az extension add --name containerapp"),
    ("The release cannot be installed: {}", "선택한 릴리스를 설치할 수 없습니다: {0}"),
    ("This computer cannot read the image signatures of the release. The installation goes on without that check.", "이 컴퓨터에서 릴리스의 이미지 서명을 읽을 수 없습니다. 서명 확인 없이 설치를 계속합니다."),
    ("The release and its images are ready.", "릴리스와 이미지가 준비되어 있습니다."),
    ("None of the newest Lifecycle Hub images in {} has an accepted signature. Enter an image with its digest, or try again later.", "{0}의 최신 Lifecycle Hub 이미지 중 서명이 확인된 것이 없습니다. 이미지를 다이제스트와 함께 입력하거나 나중에 다시 시도하세요."),
    ("The running Hub uses an image that was built from source. Enter an image with its digest, or build it from source again.", "실행 중인 Hub가 소스에서 빌드한 이미지를 사용합니다. 이미지를 다이제스트와 함께 입력하거나 소스에서 다시 빌드하세요."),
    ("This computer cannot read the newest Lifecycle Hub image from {}. Allow HTTPS to this address, or enter an image with its digest.", "이 컴퓨터에서 {0}의 최신 Lifecycle Hub 이미지를 읽을 수 없습니다. 이 주소로 HTTPS 연결을 허용하거나 이미지를 다이제스트와 함께 입력하세요."),
    ("The image {} was not checked, because its name has no registry address.", "{0} 이미지는 이름에 레지스트리 주소가 없어 확인하지 않았습니다."),
    ("Azure did not say whether a Lifecycle Hub runs already, so its image could be replaced. Check the Azure sign-in and start again, or enter an image with its digest.", "이미 실행 중인 Lifecycle Hub가 있는지 Azure에서 확인하지 못했습니다. 그대로 진행하면 실행 중인 이미지가 바뀔 수 있습니다. Azure 로그인을 확인하고 다시 시작하거나, 이미지를 다이제스트와 함께 입력하세요."),
    ("Azure cannot create resources with these names. {} Enter other names, or choose another region.", "Azure에서 이 이름으로 리소스를 만들 수 없습니다. {0} 다른 이름을 입력하거나 다른 리전을 선택하세요."),
    ("Azure did not say whether these names are free: {}.", "이 이름을 쓸 수 있는지 Azure에서 확인하지 못했습니다: {0}"),
    ("The installation uses names that exist already. {}", "이미 있는 이름을 그대로 씁니다. {0}"),
    // One name of the texts above. They come later, because a text with several names also ends like one of these.
    ("{}: Azure does not allow this name.", "{0}: Azure에서 허용하지 않는 이름입니다."),
    ("{}: the installation shares this registry of the resource group {}.", "{0}: 리소스 그룹 {1}에 있는 이 레지스트리를 함께 씁니다."),
    ("{}: the resource group {} uses this name.", "{0}: 리소스 그룹 {1}에서 쓰고 있는 이름입니다."),
    ("{}: the installation recovers this deleted Key Vault.", "{0}: 삭제된 이 Key Vault를 복구해 씁니다."),
    ("{}: a deleted Key Vault of the resource group {} in {} keeps this name until {}.", "{0}: {2} 리전의 리소스 그룹 {1}에서 삭제된 Key Vault가 {3}까지 이 이름을 차지합니다."),
    ("It belongs to FDAI, so the Lifecycle Hub does not take it.", "FDAI의 Key Vault이므로 Lifecycle Hub에서 쓰지 않습니다."),
    ("An installation in that resource group and region can recover it.", "같은 리소스 그룹과 리전에 설치하면 복구해 쓸 수 있습니다."),
    ("{}: another installation or another Azure customer uses this name.", "{0}: 다른 설치나 다른 Azure 사용자가 쓰고 있는 이름입니다."),
    ("The names that must be unique in Azure are free.", "Azure 전역에서 고유해야 하는 이름을 모두 쓸 수 있습니다."),
    ("The registry offers the image {} without a sign-in.", "로그인 없이 레지스트리에서 이미지를 받을 수 있습니다: {0}"),
    ("The registry has no image {}. Check the name and the digest.", "레지스트리에 이 이미지가 없습니다: {0}. 이름과 다이제스트를 확인하세요."),
    ("The registry gives the image {} only after a sign-in, and Container Apps pulls it without one. Use an image that is public.", "레지스트리가 로그인을 요구하는 이미지입니다: {0}. Container Apps는 로그인 없이 이미지를 받으므로 공개 이미지를 사용하세요."),
    ("This computer cannot read the image {} from its registry, so the installation can still stop there.", "이 컴퓨터에서 레지스트리의 이미지를 읽을 수 없습니다: {0}. 설치가 이 단계에서 중단될 수 있습니다."),
    ("{} offers this subscription none of the node sizes that the installation tries: {}. Choose another region, request the quota, or enter a size with --aks-vm-size.", "이 구독은 {0} 리전에서 설치에 쓰는 노드 크기를 하나도 사용할 수 없습니다: {1}. 다른 리전을 선택하거나, 할당량을 요청하거나, --aks-vm-size로 크기를 지정하세요."),
    ("The VNet {} uses its own DNS servers ({}). They must forward the privatelink zones to Azure DNS (168.63.129.16), or the apps cannot find the registry, the database and Key Vault.", "VNet {0}은(는) 자체 DNS 서버({1})를 씁니다. 이 서버가 privatelink 영역을 Azure DNS(168.63.129.16)로 전달해야 앱이 레지스트리, 데이터베이스, Key Vault를 찾을 수 있습니다."),
    ("The existing subnet {} is a /{}. The apps need /{} or larger. Enlarge the subnet, or enter another subnet name.", "기존 서브넷 {0}의 크기는 /{1}입니다. 앱에는 /{2} 이상이 필요합니다. 서브넷을 넓히거나 다른 서브넷 이름을 입력하세요."),
    ("The existing subnet {} is delegated to {}, so the apps cannot use it. Enter another subnet name.", "기존 서브넷 {0}은(는) {1} 서비스에 위임되어 앱이 쓸 수 없습니다. 다른 서브넷 이름을 입력하세요."),
    ("The existing subnet {} is already used by another resource ({}). The apps need a subnet of their own. Enter another subnet name.", "기존 서브넷 {0}을(를) 다른 리소스({1})가 쓰고 있습니다. 앱에는 전용 서브넷이 필요합니다. 다른 서브넷 이름을 입력하세요."),
    ("The existing subnet {} is used as it is.", "기존 서브넷 {0}을(를) 그대로 씁니다."),
    ("The route table {} of subnet {} cannot be read.", "서브넷 {1}의 라우팅 테이블 {0}을(를) 읽을 수 없습니다."),
    ("The route table {} already sends the default route to {} and is kept.", "라우팅 테이블 {0}의 기본 경로가 이미 {1}(으)로 향하므로 그대로 둡니다."),
    ("Subnet {} uses the route table {}, whose default route (0.0.0.0/0) goes to {} and not to {}. Correct the route, or enter the next hop that the route table uses.", "서브넷 {0}의 라우팅 테이블 {1}에서 기본 경로(0.0.0.0/0)가 {3}이(가) 아니라 {2}(으)로 향합니다. 경로를 고치거나, 라우팅 테이블이 쓰는 다음 홉을 입력하세요."),
    ("The security group of subnet {} denies outbound traffic ({}). Allow TCP 443 to the addresses in the firewall list, and TCP 445, 2049, 5432 inside the VNet.", "서브넷 {0}의 네트워크 보안 그룹이 아웃바운드 통신을 막습니다({1}). 방화벽 목록의 주소로 나가는 TCP 443과 VNet 안의 TCP 445, 2049, 5432를 허용하세요."),
    ("The VNet {} has room for the subnet {} ({}).", "VNet {0}에 서브넷 {1}을(를) 만들 빈 대역({2})이 있습니다."),
    ("The VNet {} ({}) has no free /{} for the subnet {}. Add an address range, or enter the name of a prepared subnet.", "VNet {0}({1})에 서브넷 {3}을(를) 만들 /{2} 빈 대역이 없습니다. 주소 대역을 추가하거나 준비한 서브넷 이름을 입력하세요."),
    ("The VNet {} ({}) has no free /26 for the subnet {}. Add an address range, or enter the name of a prepared subnet.", "VNet {0}({1})에 서브넷 {2}을(를) 만들 /26 빈 대역이 없습니다. 주소 대역을 추가하거나 준비한 서브넷 이름을 입력하세요."),
    ("The existing subnet {} is delegated to a service, so it cannot hold private endpoints. Enter another subnet name.", "기존 서브넷 {0}은(는) 서비스에 위임되어 Private Endpoint를 둘 수 없습니다. 다른 서브넷 이름을 입력하세요."),
    ("The resources of this installation cannot be read, so changes made by hand stay unknown.", "이 설치의 리소스를 읽을 수 없어, 손으로 바꾼 내용이 있는지 알 수 없습니다."),
    ("Resources of this installation are missing: {}. This run creates them again. Data that was only in them is lost.", "이 설치의 리소스가 없어졌습니다: {0}. 이번 실행에서 다시 만듭니다. 그 안에만 있던 데이터는 복구되지 않습니다."),
    ("Public network access was turned on: {}. The plan is private, so this run turns it off again.", "공용 네트워크 접속이 켜져 있습니다: {0}. 계획은 비공개이므로 이번 실행에서 다시 끕니다."),
    ("Somebody refused the connection of these private endpoints, or did not approve it: {}. This run does not overrule that decision. Approve the connections, or delete the endpoints so that the installation creates them again.", "누군가 이 Private Endpoint의 연결을 거부했거나 아직 승인하지 않았습니다: {0}. 설치가 그 결정을 뒤집지 않습니다. 연결을 승인하거나, 설치가 다시 만들도록 엔드포인트를 삭제하세요."),
    ("These private endpoints lost the connection to their resource: {}. This run creates them again.", "이 Private Endpoint의 리소스 연결이 끊겼습니다: {0}. 이번 실행에서 다시 만듭니다."),
    ("The resource group has public IP addresses that are not in the plan: {}. This run leaves them. Delete them if nobody needs them.", "계획에 없는 공인 IP가 리소스 그룹에 있습니다: {0}. 이번 실행은 그대로 둡니다. 쓰는 곳이 없으면 삭제하세요."),
    ("The subnet {} lost its route table, so its traffic does not pass the firewall. This run attaches the route table again.", "서브넷 {0}의 라우팅 테이블이 빠져 트래픽이 방화벽을 지나지 않습니다. 이번 실행에서 다시 연결합니다."),
    ("The peering {} on the hub lost its FDAI side and carries no traffic. The deployment deletes it and creates both sides again.", "허브의 피어링 {0}은(는) FDAI 쪽이 지워져 통신에 쓰이지 않습니다. 배포할 때 지우고 양쪽을 다시 만듭니다."),
    ("The peering {} on the hub lost its FDAI side, and Azure cannot connect it again. An administrator of the hub must delete it first: {}", "허브의 피어링 {0}은(는) FDAI 쪽이 지워졌고 Azure가 다시 연결할 수 없습니다. 허브 관리자가 먼저 지워야 합니다: {1}"),
    ("The VNet of this installation has no peering to the hub VNet {}. This run creates it again, or prints the command for the hub administrator.", "이 설치의 VNet에서 허브 VNet {0}(으)로 가는 피어링이 없습니다. 이번 실행에서 다시 만들거나, 허브 관리자가 실행할 명령을 표시합니다."),
    ("The peering {} is not connected. This run connects it again, or prints the command for the hub administrator.", "피어링 {0}이(가) 연결되어 있지 않습니다. 이번 실행에서 다시 연결하거나, 허브 관리자가 실행할 명령을 표시합니다."),
    ("These apps were stopped by hand: {}. This run starts them again.", "손으로 중지한 앱이 있습니다: {0}. 이번 실행에서 다시 시작합니다."),
    ("The newest revision of these apps does not run: {}. This run deploys them again.", "이 앱의 최신 리비전이 실행되지 않습니다: {0}. 이번 실행에서 다시 배포합니다."),
    ("These apps run an image from another registry: {}. This run sets the image of the release again.", "이 앱이 다른 레지스트리의 이미지를 씁니다: {0}. 이번 실행에서 릴리스 이미지로 되돌립니다."),
    ("These parts of the installation cannot be read: {}.", "설치의 이 부분을 읽을 수 없습니다: {0}."),
    ("The default route of {} goes to {}. The plan says {}, so this run changes it back.", "{0}의 기본 경로가 {1}(으)로 향합니다. 계획은 {2}이므로 이번 실행에서 되돌립니다."),
    ("The running installation matches its plan.", "실행 중인 설치가 계획과 같습니다."),
    ("{} offers the node size {}.", "{0} 리전에서 노드 크기 {1}을(를) 사용할 수 있습니다."),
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
            // A value can hold sentences of its own, one for each name.
            let value = value.split_inclusive(". ").map(|part| {
                let text = part.trim_end();
                detail_ko(text) + &part[text.len()..]
            });
            out = out.replace(&format!("{{{i}}}"), &value.collect::<String>());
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
        assert_eq!(
            detail_ko("Azure cannot create resources with these names. kv-a: a deleted Key Vault of the resource group rg-old in koreacentral keeps this name until 2027-03-01. An installation in that resource group and region can recover it. st1: the resource group rg-b uses this name. Enter other names, or choose another region."),
            "Azure에서 이 이름으로 리소스를 만들 수 없습니다. kv-a: koreacentral 리전의 리소스 그룹 rg-old에서 삭제된 Key Vault가 2027-03-01까지 이 이름을 차지합니다. 같은 리소스 그룹과 리전에 설치하면 복구해 쓸 수 있습니다. st1: 리소스 그룹 rg-b에서 쓰고 있는 이름입니다. 다른 이름을 입력하거나 다른 리전을 선택하세요."
        );
        assert_eq!(
            detail_ko("The installation uses names that exist already. kv-a: the installation recovers this deleted Key Vault. crx: the installation shares this registry of the resource group rg-b."),
            "이미 있는 이름을 그대로 씁니다. kv-a: 삭제된 이 Key Vault를 복구해 씁니다. crx: 리소스 그룹 rg-b에 있는 이 레지스트리를 함께 씁니다."
        );
        assert_eq!(detail_ko("A new message."), "A new message.");
    }

    /// A message added to the script without a Korean form fails here.
    #[test]
    fn every_message_of_the_check_script_has_a_korean_form() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../scripts/deployment/azure/");
        let script = ["lib/network-egress.sh", "lib/install-readiness.sh", "lib/plan-check.sh", "lib/drift-check.sh", "check-network-egress.sh"]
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
